import { expect, test } from "vitest"
import { mount } from "./app"

test("renders the desktop shell", () => {
  mount(document.body)
  expect(document.querySelector("h1")?.textContent).toBe("遠端協作")
})
