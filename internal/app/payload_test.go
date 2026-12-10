package app

import "testing"

func TestPagePayloadRoundsFractionsAndKeepsOrder(t *testing.T) {
	value := struct {
		B      float64            `json:"b"`
		A      []any              `json:"a"`
		Nested map[string]float64 `json:"nested"`
	}{
		B:      1.6077000000000001,
		A:      []any{3, -0.00000001, 2.5, "1.23456789", nil, true, []int{}},
		Nested: map[string]float64{"x": 1e-9, "y": 123456.1234567},
	}
	got, err := payload(value).MarshalJSON()
	if err != nil {
		t.Fatal(err)
	}
	want := `{"b":1.6077,"a":[3,0,2.5,"1.23456789",null,true,[]],"nested":{"x":0,"y":123456.123457}}`
	if string(got) != want {
		t.Errorf("payload = %s, want %s", got, want)
	}
}
