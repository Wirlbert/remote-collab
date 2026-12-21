import { imageRect } from "./pointer"

type Item = { separator: true } | {
  label: string
  enabled: boolean
  checked?: boolean
  id?: number
  items?: Item[]
}
type WindowItem = { id: number; title: string }
type Menu = { token: number; x: number; y: number; items: Item[] }
type Level = { panel: HTMLElement; rows: HTMLButtonElement[]; index: number }

function uint(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 && value <= 0xffffffff
}

export function validWindows(list: { token: number; items: WindowItem[] }) {
  return uint(list.token) && Array.isArray(list.items) && list.items.length <= 50
    && list.items.every(item => item && uint(item.id) && typeof item.title === "string"
      && item.title.trim().length > 0 && Array.from(item.title).length <= 128)
}

export function validMenu(menu: Menu) {
  let remaining = 300
  function valid(items: Item[], depth: number): boolean {
    return depth <= 4 && Array.isArray(items) && items.length > 0 && items.every(item => {
      if (--remaining < 0 || !item || typeof item !== "object") return false
      if ("separator" in item) return item.separator === true
      if (typeof item.label !== "string" || item.label.length > 128 || typeof item.enabled !== "boolean") return false
      return item.items !== undefined ? valid(item.items, depth + 1) : uint(item.id) || !item.enabled
    })
  }
  return uint(menu.token) && [menu.x, menu.y].every(n => Number.isFinite(n) && n >= 0 && n <= 1)
    && valid(menu.items, 1)
}

export class RemoteMenu {
  private levels: Level[] = []
  private events?: AbortController
  private previous?: HTMLElement
  get active() { return !!this.events }

  close() {
    this.events?.abort()
    this.events = undefined
    this.trim(0)
    this.previous?.focus({ preventScroll: true })
    this.previous = undefined
  }

  private trim(count: number) {
    for (const level of this.levels.splice(count)) level.panel.remove()
    this.levels.at(-1)?.rows.forEach(row => {
      if (row.hasAttribute("aria-expanded")) row.setAttribute("aria-expanded", "false")
    })
  }

  open(video: HTMLVideoElement, menu: Menu, select: (id: number) => void) {
    this.close()
    const rect = imageRect(video)
    if (!rect) return
    this.openAt(menu.items, rect.left + menu.x * rect.width, rect.top + menu.y * rect.height, select)
  }

  openWindows(button: HTMLElement, windows: WindowItem[], select: (id: number) => void) {
    this.close()
    const rect = button.getBoundingClientRect()
    const items: Item[] = windows.map(({ id, title }) => ({ id, label: title, enabled: true }))
    if (!items.length) items.push({ label: "沒有可切換的視窗", enabled: false })
    this.openAt(items, rect.left, rect.bottom, select, true)
  }

  private openAt(items: Item[], x: number, y: number, select: (id: number) => void, windows = false) {
    if (document.activeElement instanceof HTMLElement) this.previous = document.activeElement
    this.events = new AbortController()
    const { signal } = this.events
    const dismiss = () => this.close()
    const outside = (event: Event) => {
      if (this.levels.some(l => l.panel.contains(event.target as Node))) return
      event.preventDefault()
      event.stopImmediatePropagation()
      dismiss()
    }
    for (const name of ["pointerdown", "click"]) window.addEventListener(name, outside, { capture: true, signal })
    window.addEventListener("resize", dismiss, { signal })
    window.addEventListener("keydown", event => {
      event.stopImmediatePropagation()
      event.preventDefault()
      const level = this.levels.at(-1)!
      const row = level.rows[level.index]
      switch (event.key || event.code) {
        case "Escape": dismiss(); break
        case "Enter": case "NumpadEnter": row?.click(); break
        case "ArrowRight": if (row?.hasAttribute("aria-haspopup")) row.click(); break
        case "ArrowLeft":
          if (this.levels.length > 1) {
            this.trim(this.levels.length - 1)
            const parent = this.levels.at(-1)!
            parent.rows[parent.index].focus()
          }
          break
        case "ArrowUp": case "ArrowDown": {
          const dir = (event.key || event.code) === "ArrowUp" ? -1 : 1
          const n = level.rows.length
          if (n) {
            level.index = (level.index + dir + n) % n
            level.rows[level.index].focus()
          }
        }
      }
    }, { capture: true, signal })
    this.show(items, x, y, id => {
      if (!signal.aborted) { dismiss(); select(id) }
    }, windows)
  }

  private show(items: Item[], left: number, top: number, select: (id: number) => void, windows = false) {
    const panel = document.createElement("div")
    panel.setAttribute("role", "menu")
    panel.setAttribute("aria-label", windows ? "切換視窗" : "遠端選單")
    panel.className = "remote-menu"
    panel.tabIndex = -1
    const level: Level = { panel, rows: [], index: 0 }
    const depth = this.levels.push(level)
    for (const item of items) {
      if ("separator" in item) {
        panel.append(document.createElement("hr"))
        continue
      }
      const row = document.createElement("button")
      row.type = "button"
      row.setAttribute("role", item.checked ? "menuitemcheckbox" : "menuitem")
      if (item.checked) row.setAttribute("aria-checked", "true")
      row.disabled = !item.enabled
      row.tabIndex = -1
      const [label, key] = windows ? [item.label] : item.label.split("\t")
      const title = document.createElement("span")
      title.textContent = windows ? label : label.replace(/&&|&/g, match => match === "&&" ? "&" : "")
      row.append(title)
      if (key) {
        const shortcut = document.createElement("kbd")
        shortcut.textContent = key
        row.append(shortcut)
      }
      if (item.items) {
        row.setAttribute("aria-haspopup", "menu")
        row.setAttribute("aria-expanded", "false")
      }
      panel.append(row)
      if (!item.enabled) continue
      const index = level.rows.push(row) - 1
      const highlight = () => {
        this.trim(depth)
        level.index = index
        row.focus({ preventScroll: true })
      }
      const expand = () => {
        if (!item.items || row.getAttribute("aria-expanded") === "true") return
        highlight()
        row.setAttribute("aria-expanded", "true")
        const bounds = row.getBoundingClientRect()
        this.show(item.items, bounds.right, bounds.top, select)
      }
      row.onmouseenter = () => item.items ? expand() : highlight()
      row.onclick = () => {
        if (item.items) expand()
        else if (item.id !== undefined) select(item.id)
      }
    }
    document.body.append(panel)
    panel.style.left = Math.max(0, Math.min(left, window.innerWidth - panel.offsetWidth)) + "px"
    panel.style.top = Math.max(0, Math.min(top, window.innerHeight - panel.offsetHeight)) + "px"
    const initial = level.rows[0] ?? panel
    initial.focus({ preventScroll: true })
  }
}
