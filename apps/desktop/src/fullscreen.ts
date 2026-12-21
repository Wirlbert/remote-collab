import type { Command } from "./app"

export function fullscreen(bar: HTMLElement, invoke: Command, error: (e: unknown) => void, layout: () => void) {
  let events: AbortController | undefined
  const exit = bar.querySelector<HTMLButtonElement>("#exit-fullscreen")!
  let on = false
  let timer: number | undefined
  function sync(value: boolean) {
    if (value === on || (value && !events)) return
    on = value
    window.clearTimeout(timer)
    document.body.classList.toggle("fullscreen", on)
    exit.hidden = !on
    layout()
    bar.classList.remove("revealed")
  }
  function set(value: boolean) {
    sync(value)
    void invoke("set_fullscreen", { on: value }).catch(e => {
      if (on === value) sync(!value)
      error(e)
    })
  }
  function reveal() {
    window.clearTimeout(timer)
    timer = undefined
    bar.classList.add("revealed")
  }
  function hideSoon() {
    if (timer !== undefined || !bar.classList.contains("revealed")) return
    timer = window.setTimeout(() => bar.classList.remove("revealed"), 2000)
  }
  bar.onpointerenter = reveal
  bar.onpointerleave = hideSoon
  exit.onclick = () => {
    set(false)
    document.querySelector<HTMLElement>(".remote-keyboard")?.focus({ preventScroll: true })
  }

  function connected(active: boolean) {
    if (!active) {
      events?.abort()
      events = undefined
      if (on) set(false)
      return
    }
    if (events) return
    events = new AbortController()
    const { signal } = events
    window.addEventListener("keydown", event => {
      if (event.code !== "F11" && event.key !== "F11") return
      event.preventDefault()
      event.stopImmediatePropagation()
      if (!event.repeat) set(!on)
    }, { capture: true, signal })
    window.addEventListener("pointermove", event => {
      if (!on) return
      if (event.clientY < 6 || (event.target instanceof Node && bar.contains(event.target))) reveal()
      else hideSoon()
    }, { signal })
  }
  return { connected, sync }
}
