import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { mount, type Session } from "./app"
import "./style.css"

const ui = mount(document.querySelector("main")!, invoke)
void listen<boolean>("window://fullscreen", e => ui.fullscreen(e.payload)).catch(ui.error)
void listen<Session>("session://state", e => ui.update(e.payload)).catch(ui.error)

void listen<{ enabled: boolean }>("session://control", e => ui.control(e.payload.enabled)).catch(ui.error)
void listen<{ available: boolean }>("session://shortcut", e => ui.shortcut(e.payload.available)).catch(ui.error)

import type { Signal } from "./guest"
for (const name of ["webrtc://remote-sdp", "webrtc://remote-candidate"]) {
  void listen<Signal>(name, e => void ui.remote(e.payload)).catch(ui.error)
}
