// integrations/home_assistant/cards/client.ts
var e = class {
	hass;
	entry;
	constructor(e, t) {
		this.hass = e, this.entry = t;
	}
	async request(e, t, n, r) {
		let { response: i } = await this.hass.callWS({
			type: "call_service",
			domain: "registros_camaras_v2",
			service: "request",
			service_data: {
				config_entry_id: this.entry,
				method: e.toUpperCase(),
				path: t,
				...n ? { data: n } : {},
				...r ? { query: r } : {}
			},
			return_response: !0
		});
		if (!i || typeof i.ok != "boolean" || !Number.isInteger(i.status) || !i.result || typeof i.result != "object") throw Error("Respuesta no verificable.");
		return i;
	}
	async get(e, n) {
		let r = () => this.request("GET", e, void 0, n), i = await r().catch((e) => {
			if (e?.code !== "home_assistant_error") throw e;
			return r();
		});
		if (!i.ok) throw Error(t(i));
		return i.result;
	}
	async list(e) {
		let t = [];
		for (let n = 1;; n++) {
			let r = await this.get(e, {
				per_page: 100,
				page: n
			});
			if (t.push(...r.data), !r.next_page_url) return t;
		}
	}
};
function t(e) {
	let t = e.result.errors;
	return t && typeof t == "object" ? Object.entries(t).map(([e, t]) => `${e}: ${Array.isArray(t) ? t.join(" ") : String(t)}`).join("\n") : {
		401: "La clave de operador ha caducado o no es válida.",
		403: "No tienes permiso para esta operación.",
		404: "El registro o la operación ya no está disponible.",
		409: "Los datos han cambiado. Revisa una versión actual antes de guardar.",
		422: "Revisa los valores, fechas y revisiones del formulario."
	}[e.status] ?? `La aplicación respondió con el estado ${e.status}.`;
}
// integrations/home_assistant/cards/presentation.ts
function n(e) {
	let t = String(e ?? "");
	if (!/^-?\d+(?:\.\d+)?$/.test(t)) return t || "No consta";
	let [n, r = ""] = t.split("."), i = n.replace(/\B(?=(\d{3})+(?!\d))/g, "."), a = r.replace(/0+$/, "");
	return a ? `${i},${a}` : i;
}
function r(e) {
	let t = /^(\d{4})-(\d{2})-(\d{2})$/.exec(e);
	return t ? `${t[3]}/${t[2]}/${t[1]}` : e;
}
// integrations/home_assistant/cards/style.ts
var i = "\nprogress{display:block;width:100%;height:8px;accent-color:var(--primary-color);margin:4px 0 8px}\n:host{display:block;color:var(--primary-text-color);font-family:var(--paper-font-body1_-_font-family,inherit)}\n*{box-sizing:border-box}ha-card{display:flex;flex-direction:column;max-height:var(--consignas-card-max-height,calc(100dvh - 140px));padding:18px;background:var(--ha-card-background,var(--card-background-color));border-radius:var(--ha-card-border-radius,12px)}\nh2{font-size:20px;margin:0 0 12px;font-weight:600}h3{font-size:16px;margin:18px 0 8px}p{line-height:1.5;margin:8px 0}small,.muted{color:var(--secondary-text-color);line-height:1.5}\n.toolbar,.actions,.nav{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}.nav{border-bottom:1px solid var(--divider-color);padding-bottom:12px}\nbutton,select,input,textarea{font:inherit;color:inherit}button{border:1px solid var(--divider-color);border-radius:8px;padding:10px 12px;min-height:44px;background:var(--secondary-background-color);cursor:pointer}button.primary{background:var(--primary-color);color:var(--text-primary-color,#fff);border-color:transparent}button:disabled{opacity:.5;cursor:default}button.link{border:0;background:none;color:var(--primary-color);padding:4px;text-align:left;overflow-wrap:anywhere;min-height:36px}\nbutton:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible,summary:focus-visible{outline:2px solid var(--primary-color);outline-offset:2px}\n.body{min-height:0;max-height:70vh;overflow:auto;overscroll-behavior:contain;padding:2px}.status{white-space:pre-wrap;overflow-wrap:anywhere}.error{color:var(--error-color,#b00020)}.success{color:var(--success-color,#168039)}\n.metrics{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;margin:14px 0}.metric{min-width:0;padding:12px;background:var(--secondary-background-color);border-radius:10px}.metric strong{display:block;font-size:26px;margin-top:6px;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}.metric small{display:block}\ndl{margin:8px 0}dl>div{padding:7px 0;border-bottom:1px solid var(--divider-color)}dt{font-weight:600;font-size:13px}dd{margin:4px 0;overflow-wrap:anywhere}ul,ol{padding-left:22px}li{margin:6px 0}table{border-collapse:collapse;min-width:100%;font-size:13px}th,td{text-align:left;padding:8px;border-bottom:1px solid var(--divider-color);vertical-align:top}.table{overflow:auto}summary{cursor:pointer;padding:8px 0}\n.technical{font-size:13px;color:var(--secondary-text-color);margin:8px 0}.numeric{white-space:nowrap;font-variant-numeric:tabular-nums}caption{text-align:left;color:var(--secondary-text-color);padding:8px 0}.table td{min-width:100px;max-width:320px;overflow-wrap:break-word}\nlabel.field{display:block;margin:12px 0}label.field>span{display:block;margin-bottom:5px;font-weight:600}input:not([type=checkbox]),textarea,select{width:100%;padding:10px;background:var(--card-background-color);border:1px solid var(--divider-color);border-radius:6px;min-height:44px}input[type=checkbox]{width:20px;height:20px;vertical-align:middle}textarea{resize:vertical;min-height:85px}fieldset{min-width:0;margin:12px 0;padding:12px;border:1px solid var(--divider-color);border-radius:8px}legend{font-weight:600}.row{padding:8px 0;border-bottom:1px solid var(--divider-color)}.sticky{position:sticky;bottom:0;background:var(--card-background-color);padding:10px 0;margin-bottom:0}.search{margin:8px 0}.badge{display:inline-block;border-radius:20px;padding:5px 10px;background:var(--secondary-background-color)}\n@media(max-width:500px){ha-card{padding:12px}.body{max-height:72vh}fieldset{padding:8px}.metric strong{font-size:22px}}\n", a = "villarroya-01-01-102", o = [
	[
		"attention",
		"Atención",
		{}
	],
	[
		"active",
		"Activas",
		{ fact_status: "active" }
	],
	[
		"open",
		"Abiertas",
		{ status: "open" }
	],
	[
		"following",
		"En seguimiento",
		{ status: "following" }
	],
	[
		"evidence",
		"Evidencia nueva",
		{ new_evidence_since_closure: !0 }
	],
	[
		"all",
		"Todas",
		{}
	]
], s = [
	[
		"consignas-camera-card",
		"Cámara",
		"Consigna aplicada, plan y ocupación."
	],
	[
		"consignas-lot-card",
		"Nuevo lote",
		"Recepción en 102 y registro histórico."
	],
	[
		"consignas-movement-card",
		"Movimientos",
		"Traslados, divisiones y correcciones por lote."
	],
	[
		"consignas-app-card",
		"Consignas",
		"Lotes, cámaras e incidencias."
	]
];
function c(e, t, n = "") {
	let r = document.createElement(e);
	return r.className = n, t !== void 0 && (r.textContent = t), r;
}
function l(e, t, n = "") {
	let r = c("button", e, n);
	return r.type = "button", r.onclick = t, r;
}
function u(e) {
	let t = c("details");
	return t.append(c("summary", e)), t;
}
var d = () => new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Madrid" }).format(/* @__PURE__ */ new Date()), f = (e, t = d()) => (Date.parse(t) - Date.parse(e)) / 864e5, p = (e) => `${e} ${e === 1 ? "día" : "días"}`;
function m(e) {
	let t = Math.max(0, Math.floor((Date.now() - Date.parse(e)) / 6e4)), n = Math.floor(t / 60);
	return n >= 24 ? `${p(Math.floor(n / 24))} y ${n % 24} h` : `${n} h ${t % 60} min`;
}
var h = "<label>Título<input required name=\"title\" maxlength=\"255\"></label><label>Fecha<input type=\"date\" name=\"date\"></label><label>Descripción<textarea required name=\"description\" maxlength=\"10000\"></textarea></label>";
function g() {
	let e = crypto.getRandomValues(/* @__PURE__ */ new Uint8Array(16));
	e[6] = e[6] & 15 | 64, e[8] = e[8] & 63 | 128;
	let t = Array.from(e, (e) => e.toString(16).padStart(2, "0")).join("");
	return `${t.slice(0, 8)}-${t.slice(8, 12)}-${t.slice(12, 16)}-${t.slice(16, 20)}-${t.slice(20)}`;
}
var _ = (e, t) => e.querySelector(`[name="${t}"]`).value.trim(), v = (e, t) => Number(_(e, t));
function y(e, t, n) {
	e.insertAdjacentHTML("beforeend", "<label>Gravedad<select name=\"severity\"><option value=\"warning\">Aviso</option><option value=\"error\">Error</option></select></label><label>Abrir incidencia<input name=\"open_incident\" type=\"checkbox\"></label><label>Recuperación (min)<input type=\"number\" min=\"0\" required name=\"recovery_minutes\"></label><label>Título de alerta<input name=\"alert_title\" maxlength=\"255\"></label>"), e.querySelector("[name=severity]").value = String(t.severity), e.querySelector("[name=open_incident]").checked = !!t.open_incident;
	let r = e.querySelector("[name=recovery_minutes]");
	r.max = String(n), r.value = String(t.recovery_minutes ?? 0), e.querySelector("[name=alert_title]").value = String(t.title ?? ""), e.append(l("Quitar regla", () => e.remove()));
}
function b(e) {
	return {
		severity: _(e, "severity"),
		open_incident: e.querySelector("[name=open_incident]").checked,
		recovery_minutes: v(e, "recovery_minutes"),
		title: _(e, "alert_title") || null
	};
}
function x(e, t) {
	let n = c("option", e);
	return n.value = t, n;
}
function S(e, t, n) {
	e.append(x("Selecciona…", ""));
	for (let n of t) e.append(x(n.name, String(n.id)));
	n && (e.value = String(n));
}
function C(e) {
	return {
		temperature_min: _(e, "tmin"),
		temperature_max: _(e, "tmax"),
		humidity_min: _(e, "hmin"),
		humidity_max: _(e, "hmax")
	};
}
var w = "<div class=\"metrics\"><label>°C mín.<input required name=\"tmin\" type=\"number\" step=\"any\"></label><label>°C máx.<input required name=\"tmax\" type=\"number\" step=\"any\"></label><label>% mín.<input required name=\"hmin\" type=\"number\" step=\"any\"></label><label>% máx.<input required name=\"hmax\" type=\"number\" step=\"any\"></label></div>";
function T(e, t) {
	e.querySelector("[name=tmin]").value = t.temperature_min, e.querySelector("[name=tmax]").value = t.temperature_max, e.querySelector("[name=hmin]").value = t.humidity_min, e.querySelector("[name=hmax]").value = t.humidity_max;
}
var E = "<label class=\"field\">Motivo<input name=\"reason\" required maxlength=\"4096\"></label>", D = {
	fixed: "Consigna fija de salado",
	manual: "Consigna manual",
	confirmed: "Consigna aplicada",
	pending: "Pendiente de aplicar",
	empty: "Cámara vacía",
	unassigned: "Sin plan",
	open: "Abierta",
	following: "En seguimiento",
	closed: "Cerrada",
	active: "Activa",
	ended: "Finalizada",
	superseded: "Recalculada",
	recorded: "Registrada"
};
function O(e, t) {
	let r = c("section", void 0, "metric");
	return r.append(c("small", e)), t ? r.append(c("strong", `${n(t.temperature_min)}–${n(t.temperature_max)} °C`), c("strong", `${n(t.humidity_min)}–${n(t.humidity_max)} %`)) : r.append(c("p", "Sin consigna", "muted")), r;
}
function k(e, t, n) {
	if (!t.reference_created_on) return;
	let r = e.findIndex((e) => e.id === t.step_id);
	if (r < 0) return;
	let { position: i, duration_days: a } = e[r], o = e.slice(0, r).reduce((e, t) => e + (t.duration_days ?? 0), 0), s = f(t.reference_created_on, n) - o + 1;
	if (s < 1 || a && s > a) return;
	let l = `Etapa ${i} · Día ${s}`;
	if (!a) return c("div", l);
	let u = a - s, d = `${l} de ${a} · ${u === 1 ? "Queda" : "Quedan"} ${p(u)}`, m = c("div", d), h = c("progress");
	return h.max = a, h.value = s, h.setAttribute("aria-label", d), m.append(h), m;
}
var A = class extends HTMLElement {
	static getConfigElement() {
		return document.createElement("consignas-card-editor");
	}
	static getStubConfig() {
		return { entry_id: "" };
	}
	config;
	client;
	rooms = [];
	lots = [];
	ha;
	busy = !1;
	timer;
	page = 0;
	current = () => this.home();
	pending;
	header = c("header");
	nav = c("div", void 0, "nav");
	notice = c("div", "", "status");
	body = c("div", void 0, "body");
	constructor() {
		super();
		let e = c("div"), t = document.createElement("ha-card");
		this.notice.setAttribute("role", "status"), t.append(this.header, this.nav, this.notice, this.body), e.append(t), this.attachShadow({ mode: "open" }).append(c("style", i), e);
	}
	setConfig(e) {
		this.config = e, this.start();
	}
	set hass(e) {
		this.ha = e, this.client ? this.client.hass = e : this.start();
	}
	connectedCallback() {
		this.start();
	}
	disconnectedCallback() {
		clearInterval(this.timer), this.page++;
	}
	start() {
		if (!this.isConnected || !this.config || !this.ha) return;
		if (this.header.replaceChildren(), this.config.title && this.localName !== "consignas-camera-card" && this.header.append(c("h2", this.config.title)), clearInterval(this.timer), this.page++, this.body.replaceChildren(), this.nav.replaceChildren(), this.notice.replaceChildren(), !this.config.entry_id) {
			this.notice.textContent = "Selecciona la conexión de Consignas en el editor.";
			return;
		}
		this.client = new e(this.ha, this.config.entry_id), this.nav.append(l("Inicio", () => this.open(() => this.home()))), this.navigation(), this.nav.append(l("Actualizar", () => this.open(this.current)));
		let t = sessionStorage.getItem(this.key);
		this.pending = t ? JSON.parse(t) : void 0, this.pending ? this.retry() : this.open(() => this.home()), this.timer = setInterval(() => {
			this.busy || this.pending || this.notice.querySelector("button") || this.body.querySelector("form,details[open]") || this.open(this.current);
		}, 6e4);
	}
	get key() {
		return `consignas:${this.config.entry_id}:${this.localName}:${this.config.chamber_code || ""}`;
	}
	navigation() {}
	open(e, t = "") {
		if (this.busy || this.pending) return;
		let n = ++this.page;
		this.current = e, this.notice.textContent = "Cargando…", this.body.replaceChildren(), e().then((e) => {
			n === this.page && (this.body.replaceChildren(e), this.body.scrollTop = 0, this.notice.textContent = t);
		}).catch((e) => {
			n === this.page && (this.notice.textContent = e?.message || String(e));
		});
	}
	retry() {
		this.notice.replaceChildren(c("p", "Sin respuesta del servidor. Reintenta el mismo envío antes de continuar."), l("Reintentar", () => void this.send(this.pending)));
	}
	async save(e, t, n = "POST") {
		this.pending || await this.send({
			path: e,
			method: n,
			data: {
				...t,
				command_id: g()
			}
		});
	}
	async send(e) {
		if (this.busy) return;
		this.pending = e, this.busy = !0;
		let i = this.key, a = this.page;
		try {
			sessionStorage.setItem(i, JSON.stringify(e)), this.notice.textContent = "Guardando…";
			let o = await this.client.request(e.method, e.path, e.data);
			if (sessionStorage.removeItem(i), a !== this.page) return;
			if (this.pending = void 0, !o.ok) {
				this.notice.textContent = t(o);
				return;
			}
			if (o.result.review_required) {
				let t = o.result.changes, i = Array.isArray(t) ? t : t.movements;
				this.notice.replaceChildren(c("strong", "Revisa los movimientos afectados"));
				for (let e of i) {
					let t = (e) => `${r(String(e.occurred_on))} · ${e.status === "cancelled" ? "Anulado" : `${n(e.quantity)} piezas → ${this.room(e.destination_id)}`}`;
					this.notice.append(c("p", `#${e.movement_id} · Antes: ${t(e.before)}. Después: ${t(e.after)}.`));
				}
				this.notice.append(l("Confirmar cambios", () => void this.send({
					...e,
					data: {
						...e.data,
						reviewed_changes: t
					}
				}), "primary"), l("Volver", () => this.body.childElementCount ? this.notice.replaceChildren() : this.open(() => this.home())));
				return;
			}
			this.busy = !1;
			let s = e.path.match(/^\/chambers\/(\d+)\/(?:manual-|setpoint-confirmations)/);
			s ? this.open(() => this.cameras(this.rooms.find((e) => e.id === Number(s[1]))?.code), "Guardado.") : e.path.startsWith("/lot-registrations") ? this.open(() => this.registrations(), "Guardado.") : this.open(this.current, "Guardado.");
		} catch {
			a === this.page && this.retry();
		} finally {
			this.busy = !1;
		}
	}
	async catalogue() {
		[this.rooms, this.lots] = await Promise.all([this.client.list("/chambers"), this.client.list("/lots")]);
	}
	room(e) {
		return this.rooms.find((t) => t.id === e)?.name || `#${e}`;
	}
	get destinations() {
		return this.rooms.filter((e) => e.kind === "chamber" && e.code !== a);
	}
	async receive() {
		let e = c("form");
		e.innerHTML = `<label class="field">Lote<input required name="code" maxlength="255"></label><label class="field">Piezas<input required name="quantity" inputmode="numeric" pattern="[1-9][0-9]*"></label><label class="field">Entrada en 102<input type="date" name="date" required></label><p>El lote quedará en la 102. A partir de los 15 días podrás repartirlo desde su ficha en Lotes.</p>${E}<button class="primary">Registrar lote</button>`;
		let t = e.querySelector("[name=date]");
		return t.value = t.max = d(), e.onsubmit = (n) => {
			n.preventDefault(), this.save("/lots", {
				code: _(e, "code"),
				quantity: _(e, "quantity"),
				occurred_on: t.value,
				reason: _(e, "reason")
			});
		}, e;
	}
	async registrations(e) {
		let t = c("div"), n = await this.client.get("/lot-registrations", e ? { before: e } : {});
		t.append(l("Nuevo registro histórico", () => this.open(() => this.record())));
		for (let e of n.data) e.status === "pending" && t.append(c("p"), l(e.code || `Borrador ${e.registration_id}`, () => this.open(() => this.record(e.registration_id))));
		return n.next_before && t.append(l("Anteriores", () => this.open(() => this.registrations(n.next_before)))), t;
	}
	async record(e) {
		this.rooms = await this.client.list("/chambers");
		let t = e ? `/lot-registrations/${e}` : "/lot-registrations", n = e ? await this.client.get(t) : void 0, r = n?.content || {}, i = c("form");
		i.innerHTML = "<h3>Registro histórico</h3><label>Lote<input name=\"code\"></label><label>Piezas<input name=\"quantity\" inputmode=\"numeric\"></label><label>Entrada en 102<input type=\"date\" name=\"received_on\"></label><label>Destino tras 15 días<select name=\"destination\"></select></label><label>Información pendiente<textarea name=\"pending\"></textarea></label>";
		for (let e of [
			"code",
			"quantity",
			"received_on",
			"pending"
		]) i.querySelector(`[name=${e}]`).value = String(r[e] ?? "");
		S(i.querySelector("select"), this.destinations, Number(r.destination_id));
		let a = c("div"), o = (e = {}) => {
			let t = c("fieldset");
			t.innerHTML = "<legend>Movimiento</legend><label>Origen<select name=\"input\"></select></label><label>Piezas<input name=\"quantity\"></label><label>Destino<select name=\"destination\"></select></label><label>Fecha<input type=\"date\" name=\"date\"></label><label><input type=\"checkbox\"> Posición confirmada tras un periodo desconocido</label>";
			let n = t.querySelector("select");
			n.append(x("Después de 102", "intake"));
			for (let e = 1; e <= a.children.length; e++) n.append(x(`Traslado ${e}`, `${e}:moved`), x(`Resto ${e}`, `${e}:remainder`));
			n.value = String(e.input ?? "intake"), S(t.querySelector("[name=destination]"), this.rooms, Number(e.destination_id)), t.querySelector("[name=quantity]").value = String(e.quantity ?? ""), t.querySelector("[name=date]").value = String(e.occurred_on ?? ""), t.querySelector("[type=checkbox]").checked = !!e.position_confirmation, a.append(t);
		};
		for (let e of r.movements || []) o(e);
		let s = this.gaps(r.gaps || []);
		i.append(a, l("Añadir movimiento", () => o()), l("Quitar último", () => a.lastElementChild?.remove()), s), i.insertAdjacentHTML("beforeend", `<p><label><input type="checkbox" name="confirmed"> Distribución actual comprobada</label></p>${E}<button class="primary">Guardar borrador</button>`);
		let u = i.querySelector("[name=confirmed]");
		u.checked = !!r.current_confirmed, i.onsubmit = (r) => {
			r.preventDefault(), this.save(t, {
				expected_revision: n?.revision || 0,
				reason: _(i, "reason"),
				document: {
					code: _(i, "code") || null,
					quantity: _(i, "quantity") || null,
					received_on: _(i, "received_on") || null,
					destination_id: v(i, "destination") || null,
					pending: _(i, "pending") || null,
					current_confirmed: u.checked,
					gaps: this.readGaps(s),
					movements: Array.from(a.children, (e) => ({
						input: _(e, "input"),
						destination_id: v(e, "destination") || null,
						quantity: _(e, "quantity") || null,
						occurred_on: _(e, "date") || null,
						position_confirmation: e.querySelector("[type=checkbox]").checked
					}))
				}
			}, e ? "PATCH" : "POST");
		};
		let d = c("div");
		if (d.append(i), n && r.current_confirmed && n.status === "pending") {
			let e = l(`Publicar revisión ${n.revision}`, () => void this.save(`${t}/publication`, {
				expected_revision: n.revision,
				reason: "Distribución comprobada"
			}));
			i.oninput = () => {
				e.disabled = !0;
			}, d.append(e);
		}
		return d;
	}
	gaps(e) {
		let t = c("div"), n = (e) => {
			let n = c("fieldset");
			n.innerHTML = "<legend>Periodo desconocido</legend><label>Desde<input required type=\"date\" name=\"from\"></label><label>Hasta<input required type=\"date\" name=\"to\"></label>", n.querySelector("[name=from]").value = e?.from || "", n.querySelector("[name=to]").value = e?.to || "", n.append(l("Eliminar periodo", () => n.remove())), t.append(n);
		};
		return t.append(l("Añadir periodo desconocido", () => n())), e.forEach(n), t;
	}
	readGaps(e) {
		return Array.from(e.querySelectorAll("fieldset"), (e) => ({
			from: _(e, "from"),
			to: _(e, "to")
		}));
	}
	async lotList() {
		let [, e] = await Promise.all([this.catalogue(), this.client.get("/occupancy")]), t = /* @__PURE__ */ new Map();
		for (let n of e.chambers) for (let e of n.lots) e.intake?.destination_id === null && t.set(e.id, e.intake.due_on);
		let i = c("div");
		i.append(l("Recibir lote", () => this.open(() => this.receive())), l("Datos pendientes", () => this.open(() => this.registrations()))), this.lots.length || i.append(c("p", "Sin lotes"));
		for (let e of [...this.lots].reverse().sort((e, n) => Number(t.has(n.id)) - Number(t.has(e.id)))) {
			let a = c("div", void 0, "row");
			a.append(l(e.code, () => this.open(() => this.lot(e.id)), "link"), c("p", `${n(e.initial_quantity)} piezas · ${r(e.created_on)} · ${f(e.created_on)} días`));
			let o = t.get(e.id);
			o && a.append(c("strong", o <= d() ? "Reparto pendiente en 102" : `Reparto disponible el ${r(o)}`)), i.append(a);
		}
		return i;
	}
	async lot(e) {
		await this.catalogue();
		let t = `/lots/${e}`, [i, a] = await Promise.all([this.client.get(t), this.client.get(t + "/route")]), o = c("div"), { data: s, intake: p, history_knowledge: m } = i;
		o.append(c("h3", s.code), c("p", `${n(s.initial_quantity)} piezas · ${f(s.created_on)} días desde ${r(s.created_on)}`)), p && o.append(c("p", `102 · ${r(p.received_on)}` + (p.destination_id ? ` → ${this.room(p.destination_id)} · ${r(p.due_on)}` : p.pending_portion_id ? ` · Reparto disponible desde el ${r(p.due_on)}` : " · Reparto registrado")));
		let h = u("Corregir lote"), g = c("form");
		if (g.innerHTML = `<label>Código<input required name="code"></label>${E}<button>Corregir código</button>`, g.querySelector("input").value = s.code, g.onsubmit = (e) => {
			e.preventDefault(), this.save(t, {
				code: _(g, "code"),
				reason: _(g, "reason"),
				expected_revision: s.revision,
				expected_route_revision: i.route_revision
			}, "PATCH");
		}, h.append(g), p) {
			let e = c("form");
			e.innerHTML = `<label>Entrada en 102<input type="date" required name="date"></label>${p.destination_id ? "<label>Destino<select required name=\"destination\"></select></label>" : ""}${E}<button>Corregir recepción</button>`, e.querySelector("input").value = p.received_on, p.destination_id && S(e.querySelector("select"), this.destinations, p.destination_id), e.onsubmit = (n) => {
				n.preventDefault(), this.save(t + "/intake", {
					received_on: _(e, "date"),
					...p.destination_id ? { destination_id: v(e, "destination") } : {},
					reason: _(e, "reason"),
					expected_revision: p.revision,
					expected_route_revision: i.route_revision
				}, "PATCH");
			}, h.append(e);
			let n = c("form"), r = this.gaps(m.gaps);
			n.append(r), n.insertAdjacentHTML("beforeend", `${E}<button>Guardar periodos desconocidos</button>`), n.onsubmit = (e) => {
				e.preventDefault(), this.save(t + "/history-knowledge", {
					expected_revision: m.revision,
					gaps: this.readGaps(r),
					reason: _(n, "reason")
				}, "PATCH");
			}, h.append(n);
		}
		o.append(h, c("h3", "Distribución actual"));
		let y = 0;
		do {
			let e = await this.client.get(t + "/portions", y ? { after: y } : {});
			for (let t of e.data) o.append(c("p", `${this.room(t.chamber_id)} · ${n(t.quantity)} piezas · ${r(t.occurred_on)}${t.finished ? "" : ` · ${f(t.occurred_on)} días`}`)), t.finished || (p?.pending_portion_id === t.id ? p.due_on <= d() ? o.append(this.distribute(t, i.route_revision, p.due_on)) : o.append(c("p", `Podrás repartir estas piezas el ${r(p.due_on)}.`)) : p?.status !== "pending" && o.append(this.move(t), this.distribute(t, i.route_revision)));
			y = e.next_after;
		} while (y);
		o.append(c("h3", "Recorrido"));
		for (let e of a.movements) {
			let t = u(`${r(e.occurred_on)} · ${e.status === "cancelled" ? "Anulado" : `${n(e.quantity)} → ${this.room(e.destination_id)}`}`);
			e.movement_id === p?.movement_id ? t.append(c("p", "Traslado de 102. Para cambiarlo, corrige la recepción.")) : t.append(this.correct(e, a.route_revision)), o.append(t);
		}
		let b = u("Anotar incidencia"), x = c("form");
		x.innerHTML = "<label>Hecho<textarea required name=\"description\" maxlength=\"10000\"></textarea></label><label>Fecha<input type=\"date\" required name=\"date\"></label><button>Registrar</button>";
		let C = x.querySelector("[name=date]");
		return C.value = C.max = d(), x.onsubmit = (t) => {
			t.preventDefault(), this.save("/incidents", {
				lot_id: e,
				title: Array.from(_(x, "description").split("\n")[0]).slice(0, 255).join(""),
				description: _(x, "description"),
				occurred_on: _(x, "date") || null
			});
		}, b.append(x), o.append(b, l("Incidencias del lote", () => this.open(() => this.incidents(e)))), o;
	}
	distribute(e, t, r) {
		let i = u("Repartir entre cámaras"), o = c("form"), s = c("div"), f = this.rooms.filter((t) => t.kind === "chamber" && t.id !== e.chamber_id), p = BigInt(e.quantity.split(".")[0]), m = c("output", "", "field"), h = l("Añadir cámara", () => O()), g = c("button", "Registrar reparto", "primary");
		o.innerHTML = "<label>Fecha del reparto<input type=\"date\" name=\"date\" required></label>";
		let y = o.querySelector("input");
		y.value = y.max = d(), y.min = r && r > e.occurred_on ? r : e.occurred_on, o.append(s, h, m), o.insertAdjacentHTML("beforeend", `<label>Referencia en origen si hay empate<select name="reference"></select></label>${E}`);
		let b = o.querySelector("[name=reference]"), x = this.rooms.some((t) => t.id === e.chamber_id && t.code === a), C = !1;
		o.append(g);
		let w = () => Array.from(s.children, (e) => ({
			destination_id: v(e, "destination"),
			quantity: _(e, "quantity")
		})), T = (e) => /^[1-9]\d*$/.test(e) ? BigInt(e) : 0n;
		function D() {
			let e = w(), t = e.reduce((e, t) => e + T(t.quantity), 0n), r = e.map((e) => e.destination_id).filter(Boolean), i = new Set(r).size !== r.length, a = p - t;
			return m.textContent = i ? "Elige una cámara distinta en cada fila." : a < 0n ? `Sobran ${n(-a)} piezas en el reparto.` : `${n(t)} salen · ${n(a)} quedan en origen`, g.disabled = C || i || a < 0n || !e.length || e.some((e) => !e.destination_id || !T(e.quantity)), b.required = a === 0n && b.options.length > 0, b.parentElement.hidden = !b.required, h.disabled = e.length >= f.length, a;
		}
		function O() {
			let e = D(), t = c("fieldset");
			t.innerHTML = "<label>Cámara<select name=\"destination\" required></select></label><label>Piezas<input name=\"quantity\" required inputmode=\"numeric\" maxlength=\"80\" pattern=\"[1-9][0-9]*\"></label>", S(t.querySelector("select"), f), t.querySelector("input").value = e > 0n ? String(e) : "", t.append(l("Quitar cámara", () => {
				t.remove(), D();
			})), s.append(t), D();
		}
		return O(), o.oninput = D, o.onchange = D, o.onsubmit = async (n) => {
			n.preventDefault();
			let r = D();
			if (!g.disabled) {
				if (r === 0n && !x) {
					C = !0, D();
					try {
						let t = await this.client.get(`/lot-portions/${e.id}/departure-reference-choices`);
						t.length && S(b, t.map((e) => ({
							id: e,
							name: this.lots.find((t) => t.id === e)?.code ?? `Lote #${e}`
						}))), x = !0;
					} catch (e) {
						this.notice.textContent = String(e);
						return;
					} finally {
						C = !1, r = D();
					}
				}
				o.isConnected && !g.disabled && o.reportValidity() && this.save(`/lot-portions/${e.id}/distributions`, {
					expected_route_revision: t,
					occurred_on: y.value,
					allocations: w(),
					next_reference_lot_id: r === 0n && Number(b.value) || null,
					reason: _(o, "reason")
				});
			}
		}, i.append(o), i;
	}
	move(e) {
		let t = u("Trasladar"), r = c("form");
		r.innerHTML = `<label>Piezas<input required inputmode="numeric" pattern="[0-9]+" name="quantity"></label><label>Destino<select required name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><details><summary>Referencia</summary><label>Nuevo lote de referencia<select name="reference"></select></label></details>${E}<output class="field"></output><button class="primary">Trasladar</button>`, r.querySelector("input").value = e.quantity.split(".")[0];
		let i = r.querySelector("[name=date]");
		i.value = i.max = d(), i.min = e.occurred_on;
		let o = r.querySelector("[name=quantity]"), s = r.querySelector("output");
		o.oninput = () => {
			let t = o.value.trim(), r = BigInt(e.quantity.split(".")[0]), i = /^\d+$/.test(t) ? BigInt(t) : 0n, a = i > 0n && i <= r;
			o.setCustomValidity(a ? "" : `Entre 1 y ${n(r)} piezas`), s.textContent = a ? `${n(i)} salen · ${n(r - i)} quedan` : "";
		}, o.dispatchEvent(new Event("input")), S(r.querySelector("select"), this.rooms.filter((t) => t.id !== e.chamber_id));
		let l = this.rooms.some((t) => t.id === e.chamber_id && t.code === a);
		return l ? r.querySelector("details").remove() : S(r.querySelector("[name=reference]"), this.lots.map((e) => ({
			id: e.id,
			name: e.code
		}))), r.onsubmit = (t) => {
			t.preventDefault(), this.save(`/lot-portions/${e.id}/movements`, {
				quantity: _(r, "quantity"),
				destination_id: v(r, "destination"),
				occurred_on: _(r, "date"),
				reason: _(r, "reason"),
				next_reference_lot_id: l ? null : v(r, "reference") || null
			});
		}, t.append(r), t;
	}
	correct(e, t) {
		let n = c("form");
		return n.innerHTML = `<label>Piezas<input name="quantity"></label><label>Destino<select name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><label><input type="checkbox"> Anular registro</label>${E}<button>Corregir movimiento</button>`, n.querySelector("input").value = e.quantity || "", S(n.querySelector("select"), this.rooms, e.destination_id), n.querySelector("[name=date]").value = e.occurred_on, n.querySelector("[name=date]").max = d(), n.onsubmit = (r) => {
			r.preventDefault();
			let i = n.querySelector("[type=checkbox]").checked;
			this.save(`/movements/${e.movement_id}`, {
				expected_revision: e.revision,
				expected_route_revision: t,
				occurred_on: _(n, "date"),
				reason: _(n, "reason"),
				...i ? { status: "cancelled" } : {
					status: "corrected",
					quantity: _(n, "quantity"),
					destination_id: v(n, "destination")
				}
			}, "PATCH");
		}, n;
	}
	async cameras(e) {
		await this.catalogue();
		let t = this.rooms.filter((e) => e.kind !== "terminal");
		if (e) {
			let n = t.find((t) => t.code === e);
			if (!n) throw Error("Cámara no disponible");
			return this.camera(n);
		}
		let n = c("div");
		for (let e of t) {
			let t = c("div", void 0, "row");
			t.append(l(e.name, () => this.open(() => this.cameras(e.code)), "link")), n.append(t);
		}
		return n;
	}
	async stay(e, t, n) {
		let r = /* @__PURE__ */ new Map(), i = 0;
		do {
			let t = await this.client.get(`/lots/${e.lot_id}/portions`, {
				include_consumed: "true",
				limit: 100,
				...i ? { after: i } : {}
			});
			for (let e of t.data) r.set(e.id, e);
			i = t.next_after ?? 0;
		} while (i);
		let a = [];
		for (let i of e.portion_ids) {
			let e = r.get(i);
			if (!e || e.chamber_id !== t) return;
			for (; e.parent_id && e.fact_basis !== "position_confirmation";) {
				let n = r.get(e.parent_id);
				if (!n || n.chamber_id !== t) break;
				e = n;
			}
			a.push(f(e.occurred_on, n));
		}
		if (!a.length) return;
		let o = Math.min(...a), s = Math.max(...a);
		return o === s ? p(o) : `${o}–${s} días`;
	}
	async camera(e) {
		let t = c("div"), i = `/chambers/${e.id}`, o = await this.client.get(i + "/setpoint"), { state: s, on: u } = o, d = e.kind === "chamber" && e.code !== a && s.mode !== "fixed", [h, g, v] = await Promise.all([
			s.mode === "manual" && s.active_manual_id ? this.client.get(i + "/manual-setpoints", { manual_id: s.active_manual_id }).then(({ data: e }) => e.find((e) => e.id === s.active_manual_id && !e.ending)).catch(() => void 0) : void 0,
			d && s.step_id ? this.client.get(i + "/plan", { on: u }).then(({ current_version: e }) => k(e?.steps ?? [], s, u)).catch(() => void 0) : void 0,
			Promise.all(s.participants.map((t) => this.stay(t, e.id, u).catch(() => void 0)))
		]);
		this.config.chamber_code || t.append(c("h3", e.name));
		let y = c("h3", D[s.mode] || s.mode, "badge");
		if (d && s.nominal) {
			let e = document.createElement("ha-icon");
			e.setAttribute("icon", s.pending_since ? "mdi:clock-outline" : s.mode === "confirmed" ? "mdi:check-circle-outline" : "mdi:hand-back-right-outline"), e.setAttribute("aria-hidden", "true"), e.style.color = s.mode === "confirmed" && !o.outside_plan ? "var(--success-color)" : "var(--warning-color)", y.prepend(e, " ");
		}
		if (h && y.append(` · ${p(f(h.starts_on, u))}`), t.append(y), o.outside_plan && t.append(c("p", "Consigna fuera del rango de uno o más lotes.", "status")), s.pending_since && t.append(c("p", `${s.mode === "manual" ? "Cambio pendiente desde" : "Desde"} ${this.time(s.pending_since)} · ${m(s.pending_since)}`, "status")), s.applied_at && t.append(c("p", `${s.withdrawn_manual_id ? "Último ajuste físico" : "Aplicada el"} ${this.time(s.applied_at)}`)), s.mode === "fixed") t.append(O("Durante toda la estancia", s.applied));
		else if (s.applied || s.nominal) {
			let e = c("div", void 0, "metrics");
			e.append(O(s.withdrawn_manual_id || s.applied && !s.applied_at && !s.active_manual_id ? "Consigna anterior" : "Aplicada", s.applied), O("Según el plan", s.nominal)), t.append(e);
		}
		g && t.append(g), s.mode === "manual" && t.append(c("p", `Motivo: ${h?.reason || "no disponible"}`, "status")), s.next_stage_on && t.append(c("p", `Siguiente etapa: ${r(s.next_stage_on)}`));
		let b = s.participants.reduce((e, t) => e + BigInt(t.quantity.split(".")[0]), 0n), x = s.participants.length;
		t.append(c("h3", `${n(b)} piezas · ${x} ${x === 1 ? "lote" : "lotes"}`));
		for (let [e, r] of s.participants.entries()) {
			let i = [
				this.lots.find((e) => e.id === r.lot_id)?.code || r.lot_id,
				`${n(r.quantity)} piezas`,
				v[e]
			];
			r.lot_id === s.reference_lot_id && i.push("Referencia"), t.append(l(i.filter(Boolean).join(" · "), () => this.open(() => this.lot(r.lot_id)), "link"), c("br"));
		}
		let S = c("div", void 0, "actions");
		S.append(l("Reglas de cámara", () => this.open(() => this.chamberRules(e))), l("Alertas de cámara", () => this.open(() => this.alerts(!0, void 0, e.id)))), e.code === a && S.append(l("Alertas por lote en salado", () => this.open(() => this.plan(e)))), d && S.append(l("Plan de la cámara", () => this.open(() => this.plan(e))), l(s.nominal ? "Aplicar consigna del plan" : "Aplicar consigna del plan de otra fecha", () => this.open(() => this.applyPlan(e, u, !!s.nominal)), s.nominal && s.mode !== "confirmed" ? "primary" : ""), l(s.nominal ? "Aplicar otros valores" : "Registrar consigna pasada", () => this.open(async () => {
			let e = c("form");
			e.innerHTML = `<h3>Consigna manual</h3><label>Inicio<input name="starts_on" type="date" required></label>
                            <label>Retirada (opcional)<input name="ends_on" type="date"></label>
                            <p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid o desde la primera recepción si la cámara estaba vacía. Si indicas una retirada, el plan quedará pendiente de aplicar desde esa fecha. Se conservarán los últimos valores hasta el siguiente ajuste o vaciado.</p>
                            ${w}${E}<button class="primary">Aplicar</button>`;
			let t = e.querySelector("[name=starts_on]"), n = e.querySelector("[name=ends_on]");
			return t.max = n.max = u, s.nominal && (t.value = u, T(e, s.applied ?? s.nominal)), e.oninput = () => n.setCustomValidity(""), e.onsubmit = (r) => {
				r.preventDefault(), n.value && n.value <= t.value ? (n.setCustomValidity("La retirada debe ser posterior al inicio."), n.reportValidity()) : this.save(i + "/manual-setpoints", {
					starts_on: t.value,
					...n.value ? { ends_on: n.value } : {},
					limits: C(e),
					reason: _(e, "reason"),
					expected_revision: o.revision
				});
			}, e;
		})));
		let A = s.active_manual_id;
		return d && A && S.append(l("Retirar consigna manual", () => this.open(async () => this.withdrawal(i, u, o.revision, A, h)))), d && S.append(l("Historial de consignas manuales", () => this.open(() => this.withdrawals(i, u, o.revision)))), t.append(S), t;
	}
	async applyPlan(e, t, n) {
		let i = `/chambers/${e.id}/setpoint-confirmations`, a = c("form");
		a.innerHTML = "<label>Fecha de ajuste<input type=\"date\" name=\"applied_on\" required></label>\n            <p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid o desde la primera recepción si la cámara estaba vacía. Se respetan los ajustes posteriores.</p>\n            <div aria-live=\"polite\"></div><button class=\"primary\" disabled>Aplicar</button>", a.prepend(c("h3", e.name));
		let o = a.querySelector("input");
		o.max = t;
		let s = a.querySelector("div"), u = a.querySelector("button"), d = 0, f = async () => {
			let e = ++d;
			u.disabled = !0;
			let n = o.value;
			if (s.replaceChildren(), !(!n || n > t)) {
				s.textContent = "Consultando el plan…";
				try {
					let { revision: t, step_id: l, nominal: f } = await this.client.get(i + "/create", { applied_on: n });
					if (e !== d) return;
					s.replaceChildren(O(`Plan del ${r(n)}`, f), c("p", "Se registrarán estos valores como aplicados en la fecha elegida. El equipo se ajusta en la cámara.")), u.disabled = !1, a.onsubmit = (r) => {
						r.preventDefault(), !u.disabled && n === o.value && e === d && this.save(i, {
							expected_revision: t,
							step_id: l,
							applied_on: n
						});
					};
				} catch (t) {
					e === d && (s.textContent = t instanceof Error ? t.message : "No se pudo consultar el plan.");
				}
			}
		};
		return a.onsubmit = (e) => e.preventDefault(), o.oninput = () => void f(), n && (o.value = t, await f()), a.append(l("Volver a la cámara", () => this.open(() => this.cameras(e.code)))), a;
	}
	manualLabel(e) {
		let t = e.ending ? r(String(e.ending.effective_on)) : "vigente";
		return `#${e.id} · ${r(e.starts_on)} → ${t} · ${e.reason}`;
	}
	withdrawal(e, t, n, r, i) {
		let a = c("form");
		a.innerHTML = `<label>Fecha de retirada<input name="ends_on" type="date" required></label><p>La consigna del plan quedará pendiente de aplicar. Se conservarán los últimos valores hasta el siguiente ajuste o vaciado.</p><p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid.</p>${E}<button class="primary">${i?.ending ? "Corregir fecha de retirada" : "Retirar consigna manual"}</button>`, a.prepend(c("h3", i ? this.manualLabel(i) : `Consigna manual vigente #${r}`));
		let o = a.querySelector("[name=ends_on]");
		return i && (o.min = i.starts_on), o.max = i?.ending ? String(i.ending.effective_on) : t, i?.ending || (o.value = t, a.querySelector("[name=reason]").value = "Retirada de la consigna manual"), a.onsubmit = (t) => {
			t.preventDefault(), this.save(e + "/manual-setpoint-withdrawals", {
				manual_id: r,
				ends_on: o.value,
				reason: _(a, "reason"),
				expected_revision: n
			});
		}, a;
	}
	async withdrawals(e, t, n, r) {
		let i = await this.client.get(e + "/manual-setpoints", {
			...r ? { before: r } : {},
			limit: 25
		}), a = c("div");
		a.append(c("h3", "Consignas manuales")), i.data.length || a.append(c("p", "No hay consignas manuales registradas."));
		for (let r of i.data) {
			let i = this.manualLabel(r);
			a.append(r.ending ? l(i, () => this.open(async () => this.withdrawal(e, t, n, r.id, r))) : c("p", i));
		}
		return i.next_before && a.append(l("Anteriores", () => this.open(() => this.withdrawals(e, t, n, i.next_before)))), a;
	}
	time(e) {
		return new Date(e).toLocaleString("es-ES", {
			timeZone: "Europe/Madrid",
			dateStyle: "short",
			timeStyle: "short"
		});
	}
	async chamberRules(e) {
		let t = `/chambers/${e.id}/alert-rule-versions`, [{ data: n }, r] = await Promise.all([this.client.get(t), this.client.get("/alert-conditions")]), i = [], a = (/* @__PURE__ */ new Date()).toISOString(), o = 0;
		do {
			let t = await this.client.get(`/chambers/${e.id}/sensors`, {
				at: a,
				...o ? { after: o } : {}
			});
			i.push(...t.data), o = t.next_after ?? 0;
		} while (o);
		let s = n[0], u = c("form"), d = c("div");
		u.append(c("h3", `${e.name} · Reglas de cámara`), c("p", s ? `Versión ${s.revision} desde ${this.time(s.effective_at)}` : "Sin versión publicada"), c("p", "Se aplican también sin lotes. La publicación sustituye todas las reglas desde el próximo corte de cinco minutos. Para desactivarlas, quítalas y publica."));
		let f = {
			above: "Por encima",
			below: "Por debajo",
			outside: "Fuera del intervalo",
			missing: "Sin datos válidos",
			invalid: "Muestras inválidas"
		}, p = (e) => {
			let t = c("fieldset");
			t.innerHTML = "<label>Clave<input name=\"key\" required maxlength=\"80\" pattern=\"[A-Za-z0-9_\\-]+\"></label>\n                <label>Magnitud<select name=\"metric\"><option value=\"temperature\">Temperatura</option><option value=\"humidity\">Humedad</option></select></label>\n                <label>Sensor<select name=\"sensor_id\"></select></label><label>Condición<select required name=\"condition\"></select></label>\n                <label>Mínimo<input name=\"minimum\" type=\"number\" step=\"any\"></label><label>Máximo<input name=\"maximum\" type=\"number\" step=\"any\"></label>\n                <label>Duración (min)<input name=\"duration_minutes\" type=\"number\" min=\"1\" required></label>\n                <label>Ventana móvil (min, vacía para continua)<input name=\"window_minutes\" type=\"number\" min=\"1\"></label>";
			let n = t.querySelector("[name=condition]");
			for (let e of r.conditions) n.append(x(f[e.key] ?? e.key, e.key));
			let a = t.querySelector("[name=sensor_id]");
			a.append(x("Todos los de esta magnitud", ""));
			for (let e of i) a.append(x(e.name, String(e.id)));
			e.sensor_id && !i.some((t) => t.id === e.sensor_id) && a.append(x(`#${e.sensor_id} · Sin asignación actual`, String(e.sensor_id)));
			for (let n of t.querySelectorAll("[name]")) n.value = String(e[n.name] ?? "");
			for (let e of t.querySelectorAll("[name$=_minutes]")) e.max = String(r.max_duration_minutes);
			let o = () => {
				let e = r.conditions.find((e) => e.key === n.value)?.limits ?? [];
				for (let n of ["minimum", "maximum"]) {
					let r = t.querySelector(`[name=${n}]`);
					r.required = e.includes(n), r.disabled = r.parentElement.hidden = !r.required;
				}
				for (let e of a.options) {
					let n = i.find((t) => t.id === Number(e.value));
					e.disabled = !!n && n.metric !== _(t, "metric");
				}
				a.selectedOptions[0]?.disabled && (a.value = "");
			};
			n.onchange = o, t.querySelector("[name=metric]").onchange = o, o(), y(t, e.response, r.max_duration_minutes), d.append(t);
		};
		for (let e of s?.rules ?? []) p(e);
		u.append(d, l("Añadir regla", () => p({
			metric: "temperature",
			condition: "missing",
			response: {
				severity: "warning",
				open_incident: !1
			}
		}))), u.insertAdjacentHTML("beforeend", `${E}<button class="primary">Publicar reglas</button>`), u.onsubmit = (e) => {
			e.preventDefault();
			let n = Array.from(d.children, (e) => {
				let t = (t) => e.querySelector(`[name=${t}]`).disabled ? null : _(e, t);
				return {
					key: _(e, "key"),
					metric: _(e, "metric"),
					sensor_id: v(e, "sensor_id") || null,
					condition: _(e, "condition"),
					minimum: t("minimum"),
					maximum: t("maximum"),
					duration_minutes: v(e, "duration_minutes"),
					window_minutes: v(e, "window_minutes") || null,
					response: b(e)
				};
			});
			this.save(t, {
				expected_revision: s?.revision ?? 0,
				reason: _(u, "reason"),
				rules: n
			});
		}, u.append(c("h3", "Calidad de captura · 24 h"));
		for (let e of i) u.append(l(e.name, () => this.open(() => this.quality(e))));
		return u;
	}
	async quality(e) {
		let t = c("div"), { data: n } = await this.client.get(`/sensors/${e.id}/quality`);
		t.append(c("h3", `${e.name} · Calidad de captura · 24 h`));
		let r = {
			missing: "Sin muestras",
			invalid: "Sin valores válidos",
			mixed: "Muestras válidas e inválidas"
		};
		n.length || t.append(c("p", "Sin problemas de captura"));
		for (let e of n) t.append(c("p", `${r[e.reason] ?? e.reason} · ${this.time(e.from)} – ${this.time(e.to)} · ${e.windows} intervalos`));
		return t;
	}
	async plan(e) {
		let t = `/chambers/${e.id}/plan`, n = e.code === a, [{ plan: r, current_version: i }, o] = await Promise.all([this.client.get(t), this.client.get("/alert-conditions")]), s = c("form");
		n ? s.append(O("Consigna fija de salado", o.salting_limits)) : (s.innerHTML = "<label>Título<input name=\"title\" required></label><p>Duración en días. Deja vacía solo la última etapa.</p>", s.querySelector("input").value = i?.title || e.name);
		let d = c("div"), f = (e) => {
			let t = c("fieldset");
			n || (t.innerHTML = `<label>Etapa<input required name="name"></label><label>Días<input type="number" min="1" name="days"></label>${w}`), e && !n && (t.querySelector("input").value = e.name, t.querySelector("[name=days]").value = String(e.duration_days || ""), T(t, e));
			let r = u("Reglas de alertas");
			r.open = !0;
			let i = (e) => {
				let t = c("fieldset");
				t.innerHTML = "<select aria-label=\"Magnitud\" name=\"metric\"><option value=\"temperature\">Temperatura</option><option value=\"humidity\">Humedad</option></select><select name=\"mode\" aria-label=\"Modo\"><option value=\"continuous\">Continua</option><option value=\"cumulative\">Acumulada</option></select><label>Tolerancia inferior<input name=\"permitted_below\" required></label><label>Tolerancia superior<input name=\"permitted_above\" required></label><label>Horas<input name=\"duration_hours\" required></label><label>Ventana en horas (acumulada)<input name=\"window_hours\"></label>";
				for (let n of t.querySelectorAll("[name]")) n.value = String(e[n.name] ?? "");
				y(t, e.response, o.max_duration_minutes), r.append(t);
			};
			for (let t of e ? e.rules : o.plan_rules) i(t);
			r.append(l("Añadir regla", () => i(o.plan_rules[0]))), t.append(r), n || t.append(l("Quitar etapa", () => t.remove())), d.append(t);
		};
		n ? f(i?.steps[0]) : i ? i.steps.forEach(f) : f(), s.append(d), n || s.append(l("Añadir etapa", () => f())), s.insertAdjacentHTML("beforeend", `${E}<button class="primary">${n ? "Guardar reglas" : "Publicar versión"}</button>`), s.onsubmit = (e) => {
			e.preventDefault();
			let a = Array.from(d.children, (e) => ({
				name: n ? "Salado" : _(e, "name"),
				duration_days: n ? null : v(e, "days") || null,
				...n ? o.salting_limits : C(e),
				rules: Array.from(e.querySelectorAll("details fieldset"), (e) => ({
					metric: _(e, "metric"),
					mode: _(e, "mode"),
					permitted_below: _(e, "permitted_below"),
					permitted_above: _(e, "permitted_above"),
					duration_hours: _(e, "duration_hours"),
					window_hours: _(e, "mode") === "cumulative" && _(e, "window_hours") || null,
					response: b(e)
				}))
			}));
			this.save(r ? `/plans/${r.id}/versions` : t, {
				title: n ? "Salado" : _(s, "title"),
				steps: a,
				reason: _(s, "reason"),
				...r ? { expected_revision: i.revision } : {}
			});
		};
		let p = c("div");
		if (p.append(c("h3", n ? "Alertas por lote en salado" : `${e.name} · ${i ? `Versión ${i.revision}` : "Nuevo plan"}`)), !r && !n) {
			let e = await this.client.list("/plans");
			if (e.length) {
				let n = c("form");
				n.innerHTML = `<label>Copiar plan<select required name="source"></select></label>${E}<button>Copiar y aplicar</button>`, S(n.querySelector("select"), e), n.onsubmit = (e) => {
					e.preventDefault(), this.save(t, {
						source_plan_id: v(n, "source"),
						reason: _(n, "reason")
					});
				}, p.append(n);
			}
		}
		return p.append(s), p;
	}
	incidentRow(e) {
		let t = c("div", void 0, "row");
		t.append(l(e.title, () => this.open(() => this.incident(e.id)), "link"));
		let n = [
			e.occurred_on ? r(e.occurred_on) : "",
			e.chamber_id ? this.room(e.chamber_id) : "",
			e.lots?.map((e) => e.code).join(", ")
		].filter(Boolean);
		n.length && t.append(c("p", n.join(" · ")));
		let i = [
			e.fact_status === "recorded" ? "" : D[e.fact_status] || e.fact_status,
			D[e.status] || e.status,
			e.new_evidence_since_closure ? "Evidencia nueva" : ""
		].filter(Boolean);
		return t.append(c("small", i.join(" · "))), t;
	}
	async attention(e, t = 6) {
		let n = c("div"), r = o.filter(([e]) => !["attention", "all"].includes(e)), i = await Promise.all(r.map(async ([n, r, i]) => ({
			key: n,
			label: r,
			page: await this.client.get("/incidents", {
				...i,
				...e ? { lot_id: e } : {},
				limit: t
			})
		}))), a = /* @__PURE__ */ new Map();
		for (let { page: e } of i) for (let t of e.data) a.set(t.id, t);
		for (let e of [...a.values()].sort((e, t) => t.id - e.id)) n.append(this.incidentRow(e));
		a.size || n.append(c("p", "Sin incidencias que atender"));
		for (let { key: t, label: r, page: a } of i) a.next_before && n.append(l(`Más · ${r}`, () => this.open(() => this.incidents(e, void 0, t))));
		return n;
	}
	async alerts(e = !0, t, n) {
		let r = c("div"), i = await this.client.get("/alerts", {
			active: e,
			...t ? { before: t } : {},
			...n ? { chamber_id: n } : {}
		});
		r.append(c("h3", e ? "Alertas activas" : "Alertas finalizadas"), l(e ? "Ver finalizadas" : "Ver activas", () => this.open(() => this.alerts(!e, void 0, n)))), i.data.length || r.append(c("p", "Sin alertas"));
		for (let e of i.data) {
			let t = c("div");
			t.append(l(`${e.severity === "warning" ? "Aviso" : "Error"} · ${e.title}`, () => this.open(() => this.alert(e.id)), "link"), c("p", `${this.room(e.chamber_id)} · ${this.time(e.threshold_at)}`)), e.incident_id && t.append(l("Ver incidencia", () => this.open(() => this.incident(e.incident_id)))), r.append(t);
		}
		return i.next_before && r.append(l("Anteriores", () => this.open(() => this.alerts(e, i.next_before, n)))), r;
	}
	async alert(e, t) {
		let n = c("div"), r = `/alerts/${e}`, [i, a] = await Promise.all([this.client.get(r), this.client.get(r + "/measurements", t ? { before: t } : {})]), o = i.details, s = (e) => (Number(e) / 6e7).toLocaleString("es-ES", { maximumFractionDigits: 2 });
		n.append(c("h3", String(o.title)), c("p", `Inicio: ${this.time(i.starts_at)} · Umbral: ${this.time(i.threshold_at)}`), c("p", `${i.active ? "Evaluada hasta" : "Fin"}: ${this.time(i.ends_at)}`), c("p", `${i.condition === "missing" ? "Sin datos válidos" : "Condición observada"}: ${s(o.measured_microseconds)} min · Desconocido: ${s(o.unknown_microseconds)} min`)), i.incident_id && n.append(l("Ver incidencia", () => this.open(() => this.incident(i.incident_id)))), n.append(c("h3", "Mediciones actuales del periodo")), a.data.length || n.append(c("p", "Sin mediciones"));
		for (let e of a.data) n.append(c("p", `#${e.sensor_id} · ${this.time(String(e.starts_at))} · ${e.mean ?? "—"} ${e.unit} · ${e.lane === "live" ? "Directa" : "Recorder"}`));
		return a.next_before && n.append(l("Más mediciones", () => this.open(() => this.alert(e, a.next_before)))), n;
	}
	async incidents(e, t, n = "attention") {
		this.rooms.length || (this.rooms = await this.client.list("/chambers"));
		let r = c("div"), i = c("div", void 0, "toolbar");
		for (let [t, r] of o) {
			let a = l(r, () => this.open(() => this.incidents(e, void 0, t)), t === n ? "primary" : "");
			a.setAttribute("aria-pressed", String(t === n)), i.append(a);
		}
		if (r.append(i), n === "attention") return r.append(await this.attention(e)), r;
		let a = await this.client.get("/incidents", {
			...o.find(([e]) => e === n)[2],
			...e ? { lot_id: e } : {},
			...t ? { before: t } : {}
		});
		a.data.length || r.append(c("p", "Sin incidencias"));
		for (let e of a.data) r.append(this.incidentRow(e));
		return a.next_before && r.append(l("Anteriores", () => this.open(() => this.incidents(e, a.next_before, n)))), r;
	}
	async incident(e, t) {
		let n = c("div"), i = `/incidents/${e}`, [{ data: a }, o] = await Promise.all([this.client.get(i), this.client.get(i + "/actions", {
			view: "current",
			...t ? { before: t } : {}
		})]);
		if (n.append(c("h3", a.title), c("p", a.description), c("p", D[a.fact_status] || a.fact_status)), a.lots?.length && n.append(c("p", `Lotes: ${a.lots.map((e) => e.code).join(", ")}`)), a.new_evidence_since_closure && n.append(c("strong", "Nuevos datos tras el cierre")), a.deviation) {
			let e = a.deviation;
			n.append(c("p", `Inicio: ${this.time(e.starts_at)} · Umbral alcanzado: ${this.time(e.threshold_at)}`), c("p", `${e.active ? "Evaluada hasta" : "Fin"}: ${this.time(e.ends_at)}`));
		} else a.occurred_on && n.append(c("p", r(a.occurred_on)));
		if (a.origin === "manual") {
			let e = u("Corregir anotación"), t = c("form");
			t.innerHTML = `${h}<button>Guardar corrección</button>`, t.querySelector("[name=title]").value = a.title, t.querySelector("[name=date]").value = a.occurred_on ?? "", t.querySelector("textarea").value = a.description, t.onsubmit = (e) => {
				e.preventDefault(), this.save(i, {
					title: _(t, "title"),
					description: _(t, "description"),
					occurred_on: _(t, "date") || null,
					expected_revision: a.revision
				}, "PATCH");
			}, e.append(t), n.append(e);
		}
		let s = c("form");
		s.innerHTML = "<label>Estado<select name=\"status\"><option value=\"open\">Abierta</option><option value=\"following\">En seguimiento</option><option value=\"closed\">Cerrada</option></select></label><button>Guardar estado</button>", s.querySelector("select").value = a.status, s.onsubmit = (e) => {
			e.preventDefault(), this.save(i + "/management", {
				status: _(s, "status"),
				expected_revision: a.revision
			}, "PATCH");
		}, n.append(s, c("h3", "Actuaciones"));
		for (let e of o.data) {
			let t = u(String(e.description)), r = c("form");
			r.innerHTML = "<label>Descripción<textarea required name=\"description\"></textarea></label><button>Corregir actuación</button>", r.querySelector("textarea").value = String(e.description), r.onsubmit = (t) => {
				t.preventDefault(), this.save(`${i}/actions/${e.action_id}`, {
					description: _(r, "description"),
					expected_revision: e.revision
				}, "PATCH");
			}, t.append(r), n.append(t);
		}
		let d = o.next_before;
		d && n.append(l("Actuaciones anteriores", () => this.open(() => this.incident(e, d))));
		let f = c("form");
		return f.innerHTML = "<label>Nueva actuación<textarea name=\"description\" required></textarea></label><button class=\"primary\">Anotar</button>", f.onsubmit = (e) => {
			e.preventDefault(), this.save(i + "/actions", { description: _(f, "description") });
		}, n.append(f), n;
	}
	link(e, t) {
		this.nav.append(l(e, () => this.open(t)));
	}
}, j = class extends A {
	home() {
		return this.cameras(this.config.chamber_code);
	}
}, M = class extends A {
	home() {
		return this.receive();
	}
	navigation() {
		this.link("Históricos", () => this.registrations()), this.link("Lotes", () => this.lotList()), this.link("Alertas", () => this.alerts());
	}
}, N = class extends A {
	home() {
		return this.lotList();
	}
}, P = class extends A {
	async home() {
		return this.rooms = await this.client.list("/chambers"), this.attention();
	}
	navigation() {
		this.link("Cámaras", () => this.cameras()), this.link("Lotes", () => this.lotList()), this.link("Incidencias", () => this.incidents()), this.link("Alertas", () => this.alerts());
	}
}, F = class extends HTMLElement {
	config;
	state;
	entries = [];
	loading = !1;
	constructor() {
		super(), this.attachShadow({ mode: "open" });
	}
	setConfig(e) {
		this.config = { ...e }, this.render();
	}
	set hass(e) {
		this.state = e, this.loading || (this.loading = !0, e.callWS({
			type: "config_entries/get",
			domain: "registros_camaras_v2"
		}).then((e) => {
			this.entries = e, this.render();
		}));
	}
	change(e, t) {
		this.config = {
			...this.config,
			[e]: t
		}, this.dispatchEvent(new CustomEvent("config-changed", {
			detail: { config: this.config },
			bubbles: !0,
			composed: !0
		}));
	}
	render() {
		if (!this.config) return;
		let t = this.shadowRoot;
		t.replaceChildren(c("style", i));
		let n = c("label", void 0, "field");
		n.append(c("span", "Conexión de Consignas"));
		let r = c("select");
		r.append(x("Seleccionar…", "")), this.entries.forEach((e) => r.append(x(e.title, e.entry_id))), r.value = this.config.entry_id || "", r.addEventListener("change", () => {
			this.change("entry_id", r.value), this.render();
		}), n.append(r), t.append(n);
		let a = (e, n) => {
			let r = c("label", void 0, "field");
			r.append(c("span", n));
			let i = c("input");
			return i.value = String(this.config[e] || ""), i.addEventListener("change", () => this.change(e, i.value)), r.append(i), t.append(r), i;
		};
		if (this.config.type.endsWith("camera-card")) {
			let n = a("chamber_code", "Cámara"), r = c("datalist");
			r.id = "chambers", n.setAttribute("list", r.id), t.append(r), this.state && this.config.entry_id && new e(this.state, this.config.entry_id).list("/chambers").then((e) => {
				for (let t of e) r.append(x(t.name, t.code));
			}).catch(() => {
				n.placeholder = "Configura primero la clave de operador";
			});
		} else a("title", "Título");
		t.append(c("p", "La URL y la clave de operador se configuran en la integración. Las tarjetas vienen incluidas con Consignas.", "muted"));
	}
};
customElements.define("consignas-card-editor", F), customElements.define("consignas-camera-card", j), customElements.define("consignas-lot-card", M), customElements.define("consignas-movement-card", N), customElements.define("consignas-app-card", P);
var I = window;
I.customCards ||= [];
for (let [e, t, n] of s) I.customCards.push({
	type: e,
	name: t,
	description: n,
	preview: !0
});
