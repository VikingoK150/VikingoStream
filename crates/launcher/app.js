"use strict";
const $ = (id) => document.getElementById(id);
let model = null;
let formError = "",
  vpsError = "";
function showError(kind, text) {
  if (kind === "vps_error") vpsError = text || "";
  else formError = text || "";
  if (kind === "vps_error") banner("vpsWarning", vpsError);
  else if (text) toast(text, "error");
}
const send = (action, payload = {}) =>
  window.ipc.postMessage(JSON.stringify({ action, ...payload }));
function banner(id, text) {
  const node = $(id);
  if (node) {
    node.textContent = text || "";
    node.hidden = !text;
  } else if (text) toast(text, id === "notice" ? "success" : "error");
}
function el(tag, text, cls) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (cls) node.className = cls;
  return node;
}
function field(parent, label, key, value, type = "text", options) {
  const wrap = el("label", undefined, "field");
  wrap.append(el("span", label));
  let input;
  if (type === "select") {
    input = el("select");
    for (const opt of options) {
      const option = el("option", opt.label);
      option.value = opt.value;
      input.append(option);
    }
    input.value = String(value);
  } else {
    input = el("input");
    input.type = type;
    input.value = value ?? "";
    if (type === "number") {
      input.min = key === "lan_port" ? "1" : "1";
      input.max = key === "lan_port" ? "65535" : "255";
    }
    if (key === "vps") input.placeholder = "217.216.66.240:38810";
  }
  input.dataset.key = key;
  if (type === "password") {
    const box = el("div", undefined, "secret");
    const eye = el("button", "Mostrar", "secondary");
    eye.type = "button";
    eye.onclick = () => {
      const visible = input.type === "text";
      input.type = visible ? "password" : "text";
      eye.textContent = visible ? "Mostrar" : "Ocultar";
    };
    box.append(input, eye);
    wrap.append(box);
  } else wrap.append(input);
  parent.append(wrap);
  return input;
}
function toggle(parent, label, key, value) {
  const wrap = el("label", undefined, "toggle"),
    input = el("input");
  input.type = "checkbox";
  input.checked = !!value;
  input.dataset.key = key;
  wrap.append(el("span", label), input);
  parent.append(wrap);
}
function options(list) {
  return list.map((label, index) => ({ label, value: String(index) }));
}
function buildFields(role, profile) {
  const parent = $(role + "Fields");
  parent.replaceChildren();
  const host = role === "host";
  if (!host) {
    field(parent, "Nombre de la PC", "name", profile.name);
    field(parent, "IP LAN", "lan_ip", profile.lan_ip);
  } else field(parent, "Nombre para compartir", "name", profile.name);
  field(parent, "Puerto LAN", "lan_port", profile.lan_port, "number");
  field(parent, "Servidor VPS (opcional)", "vps", profile.vps);
  field(parent, "ID del Host", "host_id", profile.host_id);
  field(parent, "Secreto VPS", "vps_secret", profile.vps_secret, "password");
  field(parent, "Token E2E / LAN", "token", profile.token, "password");
  if (host) {
    const key = el("button", "Generar clave segura");
    key.onclick = () => hostCommand("generate_key");
    parent.append(key);
    field(
      parent,
      "Monitor",
      "monitor",
      model.monitor,
      "select",
      options(model.monitors),
    );
    field(parent, "Fuente de audio", "audio_pid", model.audio_pid || 0, "select", [
      {value: 0, label: "Todo el sistema (por defecto)"},
      ...(model.audio_apps || []).map(([value,label]) => ({value,label}))
    ]);
    parent.append(el("p", "Los monitores virtuales compatibles, como VirtualDrivers/Virtual-Display-Driver, se detectan automáticamente. Shift+F6 cambia de monitor durante la sesión.", "muted"));
    field(
      parent,
      "Encoder",
      "encoder",
      model.encoder,
      "select",
      ["auto", "native", "ffmpeg"].map((value) => ({ value, label: value })),
    );
    field(
      parent,
      "Salida de micrófono",
      "mic_output",
      model.mic_output || "Desactivado",
      "select",
      model.microphones.map((value) => ({ value, label: value })),
    );
  }
  {
    field(
      parent,
      "Resolución",
      "resolution",
      profile.resolution,
      "select",
      ["1080p", "720p"].map((value) => ({ value, label: value })),
    );
    field(parent, "Códec", "codec", profile.codec, "select", [
      { value: "h264", label: "H.264" },
      { value: "hevc", label: "HEVC (H.265)" },
    ]);
    field(
      parent,
      "FPS",
      "fps",
      profile.fps,
      "select",
      [30, 60, 120].map((value) => ({ value, label: String(value) })),
    );
    const presets = el("div", undefined, "share");
    for (const preset of model.quality_presets) {
      const { name, ...settings } = preset;
      const b = el("button", name);
      b.onclick = () => {
        for (const choice of presets.children)
          choice.setAttribute("aria-pressed", String(choice === b));
        for (const [key, value] of Object.entries(settings)) {
          const i = parent.querySelector(`[data-key="${key}"]`);
          if (!i) continue;
          if (i.type === "checkbox") i.checked = value;
          else i.value = value;
        }
      };
      presets.append(b);
    }
    parent.append(presets);
    field(parent, "Bitrate Mbps", "bitrate", profile.bitrate, "number");
    toggle(parent, "Bitrate adaptativo", "adaptive", profile.adaptive);
    field(
      parent,
      "Bitrate mínimo Mbps",
      "min_bitrate",
      profile.min_bitrate,
      "number",
    );
    toggle(parent, "VSync", "vsync", profile.vsync);
    toggle(parent, "Modo Inmersión", "immersion", profile.immersion);
    if (!host) {
      toggle(parent, "Micrófono remoto", "mic", profile.mic);
      field(
        parent,
        "Micrófono",
        "mic_device",
        profile.mic_device || "Predeterminado",
        "select",
        model.microphones.map((value) => ({ value, label: value })),
      );
    }
  }
  for (const [key, label] of [
    ["audio", "Audio"],
    ["input", "Teclado / Mouse"],
    ["gamepad", host ? "Mando Xbox 360" : "Mando Bluetooth / USB"],
    ["clipboard", "Portapapeles"],
  ])
    toggle(parent, label, key, profile[key]);
}
function collect() {
  let base =
    model.role === "host"
      ? { ...model.profile }
      : { ...model.profiles[model.selected] };
  const parent = $(model.role + "Fields");
  for (const input of parent.querySelectorAll("[data-key]")) {
    const key = input.dataset.key;
    if (["monitor", "encoder", "mic_output", "audio_pid"].includes(key)) continue;
    base[key] =
      input.type === "checkbox"
        ? input.checked
        : input.type === "number" || key === "fps"
          ? Number(input.value)
          : input.value;
  }
  return base;
}
function hostCommand(action) {
  const editing = $("modal").open && $("modalTitle").textContent === "Ajustes";
  if (!editing) {
    send(action, {
      profile: model.profile,
      monitor: model.monitor,
      audio_pid: model.audio_pid || 0,
      encoder: model.encoder,
      mic_output: model.mic_output,
    });
    return;
  }
  const data = {
    profile: collect(),
    audio_pid: Number($("hostFields").querySelector('[data-key="audio_pid"]').value),
    monitor: Number(
      $("hostFields").querySelector('[data-key="monitor"]').value,
    ),
    encoder: $("hostFields").querySelector('[data-key="encoder"]').value,
    mic_output: $("hostFields").querySelector('[data-key="mic_output"]').value,
  };
  send(action, data);
}
function badge(text, tone) {
  return el("span", text, "badge " + (tone || "idle"));
}
function status(data) {
  if (!model) return;
  Object.assign(model, data);
  const running = !!model.running;
  $("hostClients").hidden = !(running && model.role === "host");
  if (!running) {
    $("connectedClients").replaceChildren();
    $("clientCount").textContent = "Jugadores conectados (0/4)";
  }
  $("home").disabled = running;
  $("switchHost").disabled = running;
  $("switchClient").disabled = running;
  $("roleLock").hidden = !running;
  $("switchHost").setAttribute("aria-pressed", String(model.role === "host"));
  $("switchClient").setAttribute(
    "aria-pressed",
    String(model.role === "client"),
  );
  const badges = $("badges");
  badges.replaceChildren();
  if (model.running)
    badges.append(
      badge(
        model.tone === "online"
          ? "En línea · " + (model.profile?.vps ? "VPS" : "LAN")
          : model.status,
        model.tone,
      ),
    );
  if (model.role === "host") {
    const v = el("button", "Instalar ViGEmBus", "badge");
    if (!model.vigem) {
      v.style.cursor = "pointer";
      v.setAttribute("role", "button");
      v.tabIndex = 0;
      v.onclick = () => send("install");
      v.onkeydown = (e) => {
        if (e.key === "Enter" || e.key === " ") send("install");
      };
      badges.append(v);
    }
    $("hostStatus").textContent = model.running
      ? "Transmitiendo · " + (model.profile?.vps ? "VPS" : "LAN")
      : "Listo para transmitir";
    $("startHost").textContent = model.running
      ? "Detener transmisión"
      : "Iniciar transmisión";
    $("startHost").classList.toggle("danger", !!model.running);
    $("nextMonitor").hidden = !model.running || (model.monitors || []).length < 3;
    $("privacyMode").disabled = !model.running;
    const privacyLog = (model.logs || "").split("\n").filter(line=>line.startsWith("[host-privacy]")).pop();
    if (!model.running) {
      $("privacyMode").checked = false;
      model.privacyLog = "";
    } else if (privacyLog && privacyLog !== model.privacyLog) {
      $("privacyMode").checked = privacyLog.includes("WDA_EXCLUDEFROMCAPTURE verified");
      if (privacyLog.includes("requiere Windows")) toast("Modo privacidad requiere Windows 10 2004 o superior");
      model.privacyLog = privacyLog;
    }
    const monitorLog = (model.logs || "").match(/\[host-monitor\] (\d+)\/(\d+)/g)?.pop();
    if (model.running && monitorLog) {
      const [current,count] = monitorLog.match(/\d+/g).map(Number);
      $("nextMonitor").textContent = "Cambiar monitor (" + (current + 1) + "/" + count + ")";
      $("nextMonitor").hidden = count < 2;
    }
    for (const node of $("hostFields").querySelectorAll("input,select,button"))
      node.disabled = !!model.running;
    $("saveHost").disabled = !!model.running;
  } else {
    $("connect").disabled = !!model.running || !model.profiles?.length;
  }
  if (data.logs !== undefined) {
    $("logs").textContent = data.logs || "Listo.";
    if ($("logs").parentElement.open)
      $("logs").scrollTop = $("logs").scrollHeight;
  }
}
function render(data) {
  model = data;
  document.getElementById("minimizeTray").checked = !!data.minimize_to_tray;
  document.getElementById("startupWindows").checked = !!data.startup;
  document.getElementById("associateWindows").textContent = data.associated
    ? "Desasociar .vikingo y vikingo:// (registrado)"
    : "Asociar .vikingo y vikingo:// (no registrado)";
  const welcome = data.role === "welcome";

  $("welcomeView").hidden = !welcome;
  $("headerTools").hidden = welcome;
  $("roleSwitch").hidden = welcome;
  $("badges").hidden = welcome;
  $("hostView").hidden = data.role !== "host";
  $("clientView").hidden = data.role !== "client";
  if (data.role === "host") {
    $("hostName").textContent = data.profile.host_id || data.profile.name;
    $("lanAddress").textContent = data.ips[0] || "No hay IP LAN detectada";
    const secondary = $("secondaryIps");
    secondary.textContent =
      data.ips.length > 1
        ? "Otras interfaces: " + data.ips.slice(1).join(" · ")
        : "";
    secondary.hidden = data.ips.length <= 1;
    buildFields("host", data.profile);
  } else if (data.role === "client") {
    const p = data.profiles[data.selected];
    if (p && !($("modal").open && $("modalTitle").textContent === "Ajustes"))
      buildFields("client", p);
    else if (!p) $("clientFields").replaceChildren();
  }
  status(data);
  renderCloud(data.cloud);
}
function modal(title, build) {
  park();
  $("modalTitle").textContent = title;
  $("modalBody").replaceChildren();
  build($("modalBody"));
  if (!$("modal").open) $("modal").showModal();
}
for (const [id, role] of [
  ["home", "welcome"],
  ["welcomeHost", "host"],
  ["welcomeClient", "client"],
  ["switchHost", "host"],
  ["switchClient", "client"],
]) {
  $(id).onclick = () => {
    if (model?.role === role) return;
    showError("error", "");
    send("set_role", { role });
  };
}
$("closeModal").onclick = () => $("modal").close();
$("pasteLink").onclick = () =>
  modal("Importar enlace", (body) => {
    body.append(
      el("p", "Pega el enlace privado vikingo:// recibido del host."),
    );
    const input = el("textarea");
    input.placeholder = "vikingo://v1/…";
    const button = el("button", "Importar", "primary");
    button.onclick = () => {
      send("import_link", { link: input.value });
      $("modal").close();
    };
    body.append(input, button);
    input.focus();
  });
$("shortcuts").onclick = () =>
  modal("Atajos durante la sesión", (body) => {
    for (const line of [
      "F11 / Alt+Enter — Pantalla completa",
      "Shift+F1 — Ayuda rápida",
      "Shift+F2 — Mouse de juego / escritorio",
      "Shift+F3 — Modo Inmersión",
      "Shift+F4 — HUD de rendimiento",
      "Shift+F5 - Mostrar/ocultar barra Android",
      "Shift+F6 - Cambiar monitor",
      "Shift+F12 — Desconectar sesión",
    ])
      body.append(el("p", line));
  });
$("newPc").onclick = () => send("new");
$("importFile").onclick = () => send("import_file");
$("deletePc").onclick = () =>
  modal("Eliminar perfil", (body) => {
    body.append(
      el(
        "p",
        "¿Eliminar " +
          model.profiles[model.selected].name +
          " de tus PCs guardadas?",
      ),
    );
    const b = el("button", "Eliminar", "danger-ghost");
    b.onclick = () => {
      send("delete", { index: model.selected });
      $("modal").close();
    };
    body.append(b);
  });
$("saveClient").onclick = () => send("save", { profile: collect() });
$("connect").onclick = () => {
  showError("error", "");
  send("connect", { profile: collect() });
};
$("nextMonitor").onclick = () => send("monitor_next");
$("privacyMode").onchange = e => send("privacy", {enabled:e.target.checked});
$("startHost").onclick = () =>
  model.running ? send("stop") : hostCommand("start");
$("saveHost").onclick = () => hostCommand("save");
$("copyIp").onclick = () => send("copy_ip");
$("export").onclick = () => hostCommand("export");
$("copyLink").onclick = () => hostCommand("copy_link");
$("qr").onclick = () => hostCommand("qr");
window.receive = (message) => {
  switch (message.kind) {
    case "update":
      document.getElementById("updateText").textContent =
        "Nueva versión " + message.tag + " disponible";
      document.getElementById("updateBanner").hidden = false;
      break;
    case "host_clients": {
      const clients = message.data.clients;
      $("clientCount").textContent =
        "Jugadores conectados (" + clients.length + "/4)";
      const list = $("connectedClients");
      list.replaceChildren();
      for (const c of clients) {
        const row = el("div", undefined, "share");
        row.append(el("strong", c.name + (c.slot ? " · Mando " + c.slot : "")));
        const role = el("select");
        for (const [value, label] of [
          ["00", "Solo ver"],
          ["01", "Mando"],
          ["10", "Teclado+Mouse"],
          ["11", "Completo"],
        ]) {
          const opt = el("option", label);
          opt.value = value;
          role.append(opt);
        }
        role.value = String(+c.input) + String(+c.gamepad);
        role.onchange = () =>
          send("perm", {
            id: c.id,
            input: role.value[0] === "1",
            gamepad: role.value[1] === "1",
          });
        const kick = el("button", "Expulsar", "danger-ghost");
        kick.onclick = () => send("kick", { id: c.id });
        row.append(role, kick);
        list.append(row);
      }
      break;
    }
    case "audio_apps": {
      model.audio_apps = message.data;
      const select = $("hostFields").querySelector('[data-key="audio_pid"]');
      if (select) {
        const selected = select.value;
        select.replaceChildren();
        for (const [value,label] of [[0,"Todo el sistema (por defecto)"],...message.data]) {
          const option = el("option",label);
          option.value = value;
          select.append(option);
        }
        select.value = selected;
        if (select.selectedIndex < 0) select.value = "0";
      }
      break;
    }
    case "state":
      render(message.data);
      break;
    case "cloud":
      renderCloud(message.data);
      break;
    case "status":
      status(message.data);
      if (model.role === "client" && cloudModel) renderTeams(cloudModel);
      break;
    case "error":
    case "vps_error":
      showError(message.kind, message.text);
      break;
    case "notice":
      toast(message.text);
      break;
    case "new":
      render(message.data);
      openSettings();
      break;
    case "qr":
      modal("Compartir por QR", (body) => {
        body.append(
          el(
            "p",
            "Escanea el QR e importa el enlace. Contiene las credenciales de sesión; compártelo en privado.",
          ),
        );
        const ns = "http://www.w3.org/2000/svg",
          svg = document.createElementNS(ns, "svg"),
          width = message.rows.length;
        svg.setAttribute("viewBox", "0 0 " + (width + 8) + " " + (width + 8));
        svg.setAttribute("shape-rendering", "crispEdges");
        svg.setAttribute("role", "img");
        svg.setAttribute("aria-label", "QR del perfil VikingoStream");
        const bg = document.createElementNS(ns, "rect");
        bg.setAttribute("width", "100%");
        bg.setAttribute("height", "100%");
        bg.setAttribute("fill", "white");
        svg.append(bg);
        const path = document.createElementNS(ns, "path");
        let d = "";
        message.rows.forEach((row, y) =>
          [...row].forEach((cell, x) => {
            if (cell === "1") d += "M" + (x + 4) + " " + (y + 4) + "h1v1h-1z";
          }),
        );
        path.setAttribute("d", d);
        path.setAttribute("fill", "black");
        svg.append(path);
        body.append(svg);
        const b = el("button", "Copiar vikingo://");
        b.onclick = () => send("copy_generated_link");
        body.append(b);
      });
      break;
  }
};

let cloudModel = null,
  joinActive = false,
  approvalHandled = "";
const cloudSend = (action, data = {}, extra = {}) =>
  send(action, { cloud: data, ...extra });
function cloudButton(text, action, cls) {
  const b = el("button", text, cls);
  b.onclick = action;
  return b;
}
function cloudModal(register) {
  modal(
    register ? "Crear cuenta VikingoCloud" : "Iniciar sesión VikingoCloud",
    (body) => {
      const fields = el("div", undefined, "fields cloud-modal-fields");
      const email = field(fields, "Correo electrónico", "email", "", "email");
      const password = field(fields, "Contraseña", "password", "", "password");
      password.autocomplete = register ? "new-password" : "current-password";
      const name = register
        ? field(fields, "Nombre", "display_name", "")
        : null;
      const button = cloudButton(
        register ? "Crear cuenta" : "Iniciar sesión",
        () => {
          if (
            !email.value ||
            !password.value ||
            (register && (!name.value || password.value.length < 8))
          ) {
            toast("Introduce correo, contraseña y nombre válidos.", "error");
            return;
          }
          cloudSend(register ? "cloud_register" : "cloud_login", {
            email: email.value,
            password: password.value,
            display_name: name?.value || "",
          });
          $("modal").close();
        },
        "primary",
      );
      body.append(fields, button);
      email.focus();
    },
  );
}
$("cloudLogin").onclick = () => cloudModal(false);
$("cloudRegister").onclick = () => cloudModal(true);
$("cloudLogout").onclick = () => cloudSend("cloud_logout");
$("cloudServerSave").onclick = () =>
  cloudSend("cloud_url", { url: $("cloudServer").value });
$("cloudRefresh").onclick = () =>
  cloudModel?.user ? cloudSend("cloud_refresh") : cloudModal(false);
$("joinCode").onclick = () => {
  joinActive = true;
  modal("Unirse con código", (body) => {
    const fields = el("div", undefined, "fields");
    const code = field(fields, "Código de acceso", "code", "");
    code.placeholder = "A542";
    code.maxLength = 6;
    const name = field(
      fields,
      "Tu nombre",
      "requester_name",
      cloudModel?.user?.display_name || "",
    );
    toggle(fields, "Guardar perfil después de aprobar", "save", true);
    const status = el("p", "");
    status.id = "joinStatus";
    status.className = "muted";
    const join = cloudButton(
      "Solicitar conexión",
      () => {
        cloudSend("cloud_join", {
          code: code.value.trim().toUpperCase(),
          requester_name: name.value.trim(),
          save: fields.querySelector('[data-key="save"]').checked,
        });
        join.disabled = true;
        status.textContent = "Solicitando conexión…";
      },
      "primary",
    );
    join.id = "joinSubmit";
    const cancel = cloudButton(
      "Cancelar",
      () => {
        cloudSend("cloud_cancel");
        joinActive = false;
        $("modal").close();
      },
      "secondary",
    );
    body.append(fields, status, el("div", undefined, "share"));
    body.lastChild.append(join, cancel);
    code.focus();
  });
};
for (const [id, role] of [
  ["home", "welcome"],
  ["welcomeHost", "host"],
  ["welcomeClient", "client"],
  ["switchHost", "host"],
  ["switchClient", "client"],
]) {
  $(id).onclick = () => {
    if (model?.role === role) return;
    showError("error", "");
    send("set_role", { role });
  };
}
$("closeModal").onclick = () => {
  if (joinActive) {
    cloudSend("cloud_cancel");
    joinActive = false;
  }
  $("modal").close();
};
$("modal").addEventListener("cancel", () => {
  if (joinActive) {
    cloudSend("cloud_cancel");
    joinActive = false;
  }
});
function renderCloud(data) {
  if (!data || !model) return;
  cloudModel = data;
  const signed = !!data.user;
  $("cloudRefresh").disabled = !!data.busy;
  $("cloudRefresh").setAttribute("aria-busy", String(!!data.busy));
  $("cloudRefresh").textContent = data.busy ? "Actualizando…" : "Actualizar";
  $("cloudRefresh").prepend(icon("refresh"));
  const hasSession = !!data.has_session;
  $("cloudUser").textContent = signed
    ? data.user.email
    : hasSession
      ? "Sesión guardada · sin verificar"
      : "Sin sesión · opcional";
  $("cloudLogin").hidden = hasSession;
  $("cloudRegister").hidden = hasSession;
  $("cloudLogout").hidden = !hasSession;
  $("cloudUser").classList.toggle("cloud-online", signed);
  if (document.activeElement !== $("cloudServer"))
    $("cloudServer").value = data.url;
  if (data.error && data.error !== lastCloudError)
    toast(data.error, "error", () => cloudSend("cloud_refresh"));
  lastCloudError = data.error || "";
  $("account").replaceChildren();
  if (signed)
    $("account").append(
      el("span", data.user.email[0].toUpperCase(), "avatar"),
      el("span", data.user.email, "account-email"),
    );
  else
    $("account").textContent = signed
      ? data.user.email
      : hasSession
        ? "Verificando sesión…"
        : "Iniciar sesión";
  if (model.role === "host" && signed) {
    const box = $("codeList");
    box.replaceChildren();
    const codes = data.codes || [];
    const temp = codes.filter((c) => c.kind === "temp");
    const permanent = codes.find((c) => c.kind === "permanent");
    for (const [title, kind, items] of [
      ["Código temporal (15 min)", "temp", temp],
      ["Código permanente", "permanent", permanent ? [permanent] : []],
    ]) {
      const row = el("div", undefined, "code-row");
      row.hidden = shareTab !== (kind === "temp" ? 0 : 1);
      const info = el("div");
      info.append(
        el("strong", title),
        el(
          "small",
          kind === "temp" ? "Un uso, con aprobación" : "Válido hasta revocarlo",
        ),
      );
      row.append(info);
      for (const code of items) {
        const item = el("div", undefined, "code-actions");
        item.append(
          el("span", code.code, "code-value"),
          cloudButton("Copiar", () =>
            cloudSend("cloud_copy", { code: code.code }),
          ),
          cloudButton(
            "Revocar",
            () => cloudSend("cloud_revoke", { code: code.code }),
            "danger-ghost",
          ),
        );
        if (kind === "permanent")
          item.append(
            cloudButton("Regenerar", () =>
              cloudSend("cloud_code", { kind, regenerate: true }),
            ),
          );
        row.append(item);
      }
      if (!items.length || kind === "temp")
        row.append(
          cloudButton(
            kind === "temp" ? "Generar temporal" : "Crear permanente",
            () => cloudSend("cloud_code", { kind }),
            "secondary",
          ),
        );
      box.append(row);
    }
  }
  if (model.role === "client") renderTeams(data);
  if (joinActive) {
    const s = $("joinStatus"),
      b = $("joinSubmit");
    if (s && b) {
      if (data.join_status === "pending")
        s.textContent =
          "Esperando aprobación en el Host " + (data.join_host || "") + "…";
      else if (data.join_status === "approved") {
        joinActive = false;
        $("modal").close();
      } else if (["denied", "expired", "error"].includes(data.join_status)) {
        s.textContent =
          data.join_status === "denied"
            ? "El Host rechazó la solicitud."
            : data.join_status === "expired"
              ? "La solicitud expiró."
              : data.error || "Falló la solicitud.";
        b.disabled = false;
      }
    }
  }
  if (model.role === "host") {
    const reqs = data.requests || [];
    if (!reqs.some((r) => r.id === approvalHandled)) approvalHandled = "";
    const request = reqs.find((r) => r.id !== approvalHandled);
    const dialog = $("approval");
    if (!request) {
      if (dialog.open) dialog.close();
      return;
    }
    $("approvalText").textContent =
      request.requester_name +
      " quiere conectarse usando el código " +
      request.code;
    $("approvalTime").textContent =
      "Expira en " + request.expires_in_secs + " s";
    $("approve").onclick = () => {
      approvalHandled = request.id;
      cloudSend("cloud_decision", { id: request.id, approved: true });
      dialog.close();
    };
    $("deny").onclick = () => {
      approvalHandled = request.id;
      cloudSend("cloud_decision", { id: request.id, approved: false });
      dialog.close();
    };
    if (!dialog.open) dialog.showModal();
  }
}

document.getElementById("associateWindows").onclick = () => send("associate");
document.getElementById("checkUpdates").onclick = () => send("check_updates");
document.getElementById("downloadUpdate").onclick = () =>
  send("download_update");
const paths = {
  lock: '<rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>',
  refresh:
    '<path d="M20 7v5h-5M4 17v-5h5M5 9a8 8 0 0 1 14-3l1 6M4 12l1 6a8 8 0 0 0 14-3"/>',
  monitor:
    '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8m-4-4v4"/>',
  laptop:
    '<rect x="4" y="3" width="16" height="13" rx="2"/><path d="M2 20h20l-2-4H4z"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2M19 5l-2 2M7 17l-2 2"/>',
  help: '<circle cx="12" cy="12" r="9"/><path d="M9 9a3 3 0 1 1 4 3c-1 .5-1 1-1 2m0 3h.01"/>',
  copy: '<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M16 8V3H3v13h5"/>',
  trash: '<path d="M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7"/>',
};
function icon(name) {
  const holder = el("span");
  holder.innerHTML =
    '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
    paths[name] +
    "</svg>";
  return holder.firstChild;
}
for (const [id, name] of [
  ["hostIcon", "monitor"],
  ["clientIcon", "laptop"],
  ["settings", "gear"],
  ["shortcuts", "help"],
  ["copyIp", "copy"],
  ["roleLock", "lock"],
])
  $(id).append(icon(name));
function iconButton(name, label, action) {
  const b = cloudButton("", action, "icon-button");
  b.title = label;
  b.setAttribute("aria-label", label);
  b.append(icon(name));
  return b;
}
function toast(message, tone = "success", retry) {
  const node = el("div", undefined, "toast " + tone);
  node.append(
    el("span", message),
    cloudButton("Cerrar", () => node.remove(), "secondary"),
  );
  if (retry)
    node.append(
      cloudButton("Reintentar", () => {
        node.remove();
        retry();
      }),
    );
  const container = $("toasts");
  const activeDialog = $("approval").open
    ? $("approval")
    : $("modal").open
      ? $("modal")
      : document.body;
  activeDialog.append(container);
  container.append(node);
  if (tone === "success") setTimeout(() => node.remove(), 4000);
}
let lastHostsKey = "",
  lastCloudError = "",
  filter = "all",
  deletePending = "",
  shareTab = 0;
function renderTeams(data) {
  const locals = model.profiles || [],
    hosts = data.hosts || [];
  const loading =
    data.has_session && !data.hostsLoaded && (data.busy || !data.user);
  const both = locals.length && hosts.length;
  $("filters").hidden = !both;
  if (!both) filter = "all";
  for (const b of $("filters").querySelectorAll("button"))
    b.setAttribute("aria-pressed", String(b.dataset.filter === filter));
  if (!data.busy) deletePending = "";
  const key = JSON.stringify([
    locals,
    hosts,
    loading,
    filter,
    deletePending,
    model.running,
  ]);
  if (key === lastHostsKey) return;
  lastHostsKey = key;
  const box = $("profileList");
  box.replaceChildren();
  const entries = [
    ...hosts.map((p, index) => ({ p, index, cloud: true })),
    ...locals.map((p, index) => ({ p, index, cloud: false })),
  ];
  for (const { p, index, cloud } of entries) {
    if (filter !== "all" && filter !== (cloud ? "cloud" : "local")) continue;
    const card = el("article", undefined, "profile card");
    const head = el("div", undefined, "card-top");
    const sameLan =
      cloud &&
      p.lan_ip &&
      Array.isArray(model.ips) &&
      model.ips.some(
        (ip) =>
          ip &&
          ip.split(".").slice(0, 3).join(".") ===
            p.lan_ip.split(".").slice(0, 3).join("."),
      );
    head.append(
      badge(
        cloud ? (p.online ? "En línea" : "Desconectado") : "Local LAN",
        cloud && p.online ? "online" : "idle",
      ),
      badge(
        cloud ? (sameLan ? "Mi cuenta · LAN" : "Mi cuenta") : "Local",
        "origin",
      ),
    );
    const hostLabel =
      p.host_id && p.host_id.startsWith("android-")
        ? "Android"
        : p.host_id || p.lan_ip;
    card.append(
      head,
      el("h3", cloud ? p.display_name : p.name),
      el(
        "small",
        [
          hostLabel,
          p.resolution || "1080p",
          (p.fps || 60) + " FPS",
          (p.bitrate || 35) + " Mbps",
        ].join(" · "),
      ),
    );
    const actions = el("div", undefined, "team-actions");
    const connect = cloudButton(
      "Conectar",
      () => {
        if (cloud)
          cloudSend("cloud_connect", { host_id: p.host_id }, { index });
        else {
          send("select", { index });
          send("connect", { profile: p });
        }
      },
      "primary",
    );
    connect.disabled = !!model.running || (cloud && !p.online);
    const del = iconButton("trash", "Eliminar", () =>
      modal("Eliminar equipo", (body) => {
        body.append(
          el("p", "¿Eliminar " + (cloud ? p.display_name : p.name) + "?"),
          cloudButton(
            "Eliminar",
            () => {
              if (cloud) {
                deletePending = p.host_id;
                cloudSend("cloud_delete_host", { host_id: p.host_id });
              } else send("delete", { index });
              $("modal").close();
            },
            "danger-ghost",
          ),
        );
      }),
    );
    if (deletePending === p.host_id && cloud) {
      del.disabled = true;
      del.setAttribute("aria-busy", "true");
      del.title = "Eliminando…";
    }
    actions.append(
      connect,
      iconButton("gear", "Ajustes", () => {
        if (cloud)
          modal("Calidad del equipo", (body) =>
            body.append(
              el(
                "p",
                p.resolution + " · " + p.fps + " FPS · " + p.bitrate + " Mbps",
              ),
            ),
          );
        else {
          send("select", { index });
          model.selected = index;
          buildFields("client", p);
          openSettings();
        }
      }),
      del,
    );
    card.append(actions);
    box.append(card);
  }
  if (loading)
    for (let i = 0; i < 2; i++) {
      const sk = el("div", undefined, "card skeleton");
      sk.append(el("div"), el("div"), el("div"));
      box.append(sk);
    }
  if (!entries.length && !loading) {
    const empty = el("div", undefined, "empty");
    empty.append(
      icon("monitor"),
      el("h2", "Todavía no tienes equipos"),
      el("p", "Agrega un equipo o usa un código de acceso."),
      cloudButton(
        data.user ? "Unirse con código" : "Iniciar sesión en VikingoCloud",
        () => (data.user ? $("joinCode").click() : cloudModal(false)),
        "primary",
      ),
      cloudButton("+ Agregar equipo", () => $("addPc").click()),
    );
    box.append(empty);
  }
}
$("filters").onclick = (e) => {
  if (e.target.dataset.filter) {
    filter = e.target.dataset.filter;
    renderTeams(cloudModel);
  }
};
function park() {
  for (const id of [
    "hostFields",
    "clientFields",
    "generalOptions",
    "cloudOptions",
    "logs",
    "codeList",
    "accountCard",
  ]) {
    const n = $(id);
    if (n && !$("parking").contains(n)) $("parking").append(n);
  }
}
$("modal").addEventListener("close", () => {
  if (!$("modal").open) park();
});
$("account").onclick = () =>
  modal("Cuenta VikingoCloud", (body) => body.append($("accountCard")));
$("addPc").onclick = () =>
  modal("Agregar equipo", (body) => {
    for (const [label, id] of [
      ["Importar archivo .vikingo", "importFile"],
      ["Pegar enlace vikingo://", "pasteLink"],
      ["Agregar PC manual (LAN)", "newPc"],
    ])
      body.append(
        cloudButton(label, () => {
          $("modal").close();
          $(id).click();
        }),
      );
  });
function tabs(body, labels, select) {
  const nav = el("nav", undefined, "tabs");
  labels.forEach((label, i) =>
    nav.append(
      cloudButton(label, () => {
        for (const b of nav.children)
          b.setAttribute("aria-pressed", String(b === nav.children[i]));
        select(i);
      }),
    ),
  );
  body.append(nav);
  nav.firstChild.setAttribute("aria-pressed", "true");
}
function openSettings() {
  const host = model.role === "host",
    fields = $(model.role + "Fields");
  const profile = host ? model.profile : model.profiles?.[model.selected];
  if (profile) buildFields(model.role, profile);
  if (host) send("audio_apps");
  $("minimizeTray").checked = !!model.minimize_to_tray;
  $("startupWindows").checked = !!model.startup;
  modal("Ajustes", (body) => {
    const panels = [
      "General",
      "Video y Audio",
      "Red y Seguridad",
      "Diagnóstico",
    ].map(() => el("div", undefined, "settings-panel fields"));
    tabs(
      body,
      ["General", "Video y Audio", "Red y Seguridad", "Diagnóstico"],
      (i) => panels.forEach((p, j) => (p.hidden = i !== j)),
    );
    const general = ["name", "monitor"],
      network = ["lan_ip", "lan_port", "vps", "host_id", "vps_secret", "token"];
    fields.querySelectorAll(":scope > *").forEach((n) => {
      const key = n.querySelector("[data-key]")?.dataset.key;
      const idx = general.includes(key)
        ? 0
        : network.includes(key) || n.tagName === "BUTTON"
          ? 2
          : 1;
      n.dataset.category = idx;
    });
    panels[0].append($("generalOptions"));
    panels[2].append($("cloudOptions"));
    panels[3].append(
      $("logs"),
      cloudButton("Copiar logs", () => send("copy_logs")),
    );

    const show = (i) => {
      for (const n of fields.children)
        n.hidden = Number(n.dataset.category) !== i;
    };
    body.children[0].addEventListener("click", (e) => {
      const i = [...body.children[0].children].indexOf(e.target);
      if (i >= 0) show(i);
    });
    show(0);
    body.append(fields, ...panels);
    panels.forEach((p, j) => (p.hidden = j !== 0));
    const footer = el("div", undefined, "modal-footer");
    const save = cloudButton(
      "Guardar cambios",
      () => {
        if (host) hostCommand("save");
        else if (model.profiles?.length) send("save", { profile: collect() });
        if ($("minimizeTray").checked !== !!model.minimize_to_tray)
          send("minimize_to_tray", { enabled: $("minimizeTray").checked });
        if ($("startupWindows").checked !== !!model.startup)
          send("startup", { enabled: $("startupWindows").checked });
        $("modal").close();
      },
      "primary",
    );
    if (model.running)
      body.append(
        el("p", "Detén la transmisión antes de guardar cambios.", "muted"),
      );
    save.disabled = !!model.running || (!host && !model.profiles?.length);
    footer.append(
      cloudButton("Cancelar", () => $("modal").close()),
      save,
    );
    body.append(footer);
  });
}
$("settings").onclick = openSettings;
$("shareAccess").onclick = () =>
  modal("Compartir acceso", (body) => {
    const panel = el("div", undefined, "settings-panel");
    const show = (i) => {
      shareTab = i;
      park();
      panel.replaceChildren();
      if (i < 2) {
        if (!cloudModel?.user)
          panel.append(
            cloudButton("Iniciar sesión", () => cloudModal(false), "primary"),
          );
        else {
          panel.append($("codeList"));
          for (const [j, row] of [...$("codeList").children].entries())
            row.hidden = i !== j;
        }
      } else if (i === 2)
        panel.append(
          cloudButton("Mostrar QR", () => hostCommand("qr"), "primary"),
          cloudButton("Copiar enlace", () => hostCommand("copy_link")),
        );
      else
        panel.append(
          cloudButton(
            "Exportar perfil .vikingo",
            () => hostCommand("export"),
            "primary",
          ),
        );
    };
    tabs(
      body,
      ["Código rápido", "Código permanente", "QR y enlace", "Archivo .vikingo"],
      show,
    );
    body.append(panel);
    show(0);
    if (cloudModel?.user) cloudSend("cloud_refresh");
  });
for (const id of ["modal", "approval"])
  $(id).addEventListener("close", () => document.body.append($("toasts")));
send("ready");
