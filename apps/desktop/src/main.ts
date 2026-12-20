import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { mount, type Session } from "./app"
import "./style.css"

const ui = mount(document.querySelector("main")!, invoke)
void listen<Session>("session://state", e => ui.update(e.payload)).catch(ui.error)
void listen<{ requestId: string; guestName: string }>("session://consent-request",
  e => ui.consent(e.payload.requestId, e.payload.guestName)).catch(ui.error)
