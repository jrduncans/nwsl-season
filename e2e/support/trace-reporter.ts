import { cpus } from "node:os";
import {
  ROOT_CONTEXT,
  SpanStatusCode,
  trace,
  type Attributes,
  type Context,
  type Span,
  type Tracer,
} from "@opentelemetry/api";
import { OTLPTraceExporter } from "@opentelemetry/exporter-trace-otlp-http";
import {
  defaultResource,
  detectResources,
  envDetector,
  resourceFromAttributes,
} from "@opentelemetry/resources";
import { BatchSpanProcessor, TracerProvider } from "@opentelemetry/sdk-trace";
import type {
  FullConfig,
  FullResult,
  Reporter,
  TestCase,
  TestResult,
  TestStep,
} from "@playwright/test/reporter";
import { testName } from "./names.ts";
import { parseStep, type StepKind } from "./steps.ts";

/** The span for each kind of step, and the attribute that holds the step's detail. */
const spans: Record<StepKind, [name: string, attribute: string]> = {
  visit: ["e2e.visit", "url.path"],
  "build site": ["e2e.fixture.build", "e2e.fixture"],
  axe: ["e2e.axe", "url.path"],
};

/** Which run this is, and on what computer. Runner CPU models vary, and so do times. */
function describeRun(config: FullConfig): Attributes {
  const { env } = process;
  const processors = cpus();
  return {
    "service.name": "nwsl-season-e2e",
    "cicd.pipeline.name": env.GITHUB_WORKFLOW,
    "cicd.pipeline.run.id": env.GITHUB_RUN_ID,
    "cicd.pipeline.run.attempt": env.GITHUB_RUN_ATTEMPT,
    "cicd.pipeline.trigger": env.GITHUB_EVENT_NAME,
    "vcs.ref.head.name": env.GITHUB_HEAD_REF || env.GITHUB_REF_NAME,
    "vcs.ref.head.revision": env.GITHUB_SHA,
    "host.cpu.model.name": processors[0]?.model,
    "host.cpu.count": String(processors.length),
    "e2e.language": "typescript",
    "e2e.parallel": String(config.workers),
    "e2e.shard": config.shard ? String(config.shard.current) : undefined,
  };
}

/**
 * Exports a trace of the run when the standard OTLP endpoint variables are set, which CI
 * does only when it has a Honeycomb key (docs/telemetry/README.md "CI traces"). A failed
 * export is reported, and never fails the run.
 */
export default class TraceReporter implements Reporter {
  #provider: TracerProvider | undefined;
  #tracer: Tracer | undefined;
  #suite: Span | undefined;
  #context: Context = ROOT_CONTEXT;

  onBegin(config: FullConfig): void {
    const { OTEL_EXPORTER_OTLP_ENDPOINT, OTEL_EXPORTER_OTLP_TRACES_ENDPOINT } = process.env;
    if (!OTEL_EXPORTER_OTLP_ENDPOINT && !OTEL_EXPORTER_OTLP_TRACES_ENDPOINT) return;
    this.#provider = new TracerProvider({
      // OTEL_SERVICE_NAME and OTEL_RESOURCE_ATTRIBUTES can replace these.
      resource: defaultResource()
        .merge(resourceFromAttributes(describeRun(config)))
        .merge(detectResources({ detectors: [envDetector] })),
      spanProcessors: [new BatchSpanProcessor({ exporter: new OTLPTraceExporter() })],
    });
    this.#tracer = this.#provider.getTracer("nwsl-season-e2e");
    this.#suite = this.#tracer.startSpan("e2e.suite", {}, ROOT_CONTEXT);
    this.#context = trace.setSpan(ROOT_CONTEXT, this.#suite);
  }

  onTestEnd(test: TestCase, result: TestResult): void {
    if (!this.#tracer) return;
    const name = testName(test);
    const span = this.#tracer.startSpan(
      name,
      {
        startTime: result.startTime,
        attributes: {
          "test.name": name,
          "test.skipped": result.status === "skipped",
          "test.retry": result.retry,
        },
      },
      this.#context,
    );
    if (result.status !== "passed" && result.status !== "skipped") {
      span.setStatus({ code: SpanStatusCode.ERROR, message: "test failed" });
    }
    this.#steps(result.steps, trace.setSpan(this.#context, span));
    span.end(result.startTime.getTime() + result.duration);
  }

  async onEnd(result: FullResult): Promise<void> {
    if (!this.#provider || !this.#suite) return;
    if (result.status !== "passed") {
      this.#suite.setStatus({ code: SpanStatusCode.ERROR, message: "E2E suite failed" });
    }
    this.#suite.end();
    try {
      await this.#provider.shutdown();
    } catch (error) {
      console.error("E2E telemetry:", error);
    }
  }

  printsToStdio(): boolean {
    return false;
  }

  #steps(steps: TestStep[], parent: Context): void {
    for (const step of steps) {
      const parsed = parseStep(step.title);
      if (parsed) {
        const [name, attribute] = spans[parsed.kind];
        const span = this.#tracer!.startSpan(
          name,
          { startTime: step.startTime, attributes: { [attribute]: parsed.detail } },
          parent,
        );
        if (step.error) span.setStatus({ code: SpanStatusCode.ERROR });
        span.end(step.startTime.getTime() + step.duration);
      }
      this.#steps(step.steps, parent);
    }
  }
}
