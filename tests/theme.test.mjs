import { test } from "node:test"
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"

const css = readFileSync(new URL("../src/ui.css", import.meta.url), "utf8")
function luminance(token) {
  const match = css.match(new RegExp("--" + token + ":\\s*#([a-f0-9]{6})\\b", "i"))
  assert.ok(match, "Missing theme color " + token)
  const [r, g, b] = match[1].match(/../g).map((hex) => {
    const v = parseInt(hex, 16) / 255
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
  })
  return r * 0.2126 + g * 0.7152 + b * 0.0722
}

test("Small labels, edge types and primary actions retain readable contrast", () => {
  for (const token of ["muted", "accent", "http", "event"]) {
    assert.ok((luminance(token) + 0.05) / (luminance("surface") + 0.05) >= 4.5, token)
  }
  assert.ok((luminance("accent") + 0.05) / (luminance("base") + 0.05) >= 4.5)
})
