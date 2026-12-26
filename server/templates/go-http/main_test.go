package main

import (
	"net/http/httptest"
	"testing"
)

func TestRoutes(t *testing.T) {
	handler := routes()
	for _, test := range []struct {
		method, path string
		status       int
	}{
		{"GET", "/health", 200},
		{"GET", "/other", 404},
		{"POST", "/health", 405},
	} {
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, httptest.NewRequest(test.method, test.path, nil))
		if w.Code != test.status {
			t.Errorf("%s %s: got %d, want %d", test.method, test.path, w.Code, test.status)
		}
		if test.status == 200 && (w.Header().Get("Content-Type") != "application/json" || w.Body.String() != `{"status":"ok"}`) {
			t.Errorf("unexpected health response: %s %s", w.Header(), w.Body)
		}
	}
}
