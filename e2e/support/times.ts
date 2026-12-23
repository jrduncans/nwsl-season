/** A time zone, with its offset, which never changes, and the name Chrome gives it. */
export interface Zone {
  id: string;
  minutes: number;
  label: string;
}

export const utc: Zone = { id: "UTC", minutes: 0, label: "UTC" };
export const tokyo: Zone = { id: "Asia/Tokyo", minutes: 9 * 60, label: "GMT+9" };
export const kolkata: Zone = { id: "Asia/Kolkata", minutes: 5 * 60 + 30, label: "GMT+5:30" };

/** Makes the narrow space that browsers put before AM and PM an ordinary one. */
export function plainSpaces(text: string): string {
  return text.replaceAll(/\s+/g, " ").trim();
}

/**
 * The parts of an instant's local time, such as "Fri", "Oct 2", and "4:00 AM GMT+9". It
 * applies the offset itself, rather than ask for the zone as the site's scripts do.
 */
export function localParts(instant: string, zone: Zone) {
  const local = new Date(Date.parse(instant) + zone.minutes * 60_000);
  const format = (options: Intl.DateTimeFormatOptions) =>
    plainSpaces(new Intl.DateTimeFormat("en-US", { ...options, timeZone: "UTC" }).format(local));
  return {
    weekday: format({ weekday: "short" }),
    day: format({ month: "short", day: "numeric" }),
    time: `${format({ hour: "numeric", minute: "2-digit" })} ${zone.label}`,
  };
}

/** How the site's scripts write an instant: "Fri, Oct 2 at 4:00 AM GMT+9". */
export function localTime(instant: string, zone: Zone): string {
  const { weekday, day, time } = localParts(instant, zone);
  return `${weekday}, ${day} at ${time}`;
}
