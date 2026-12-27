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
var i = "\nprogress{display:block;width:100%;height:8px;accent-color:var(--primary-color);margin:4px 0 8px}\n:host{display:block;color:var(--primary-text-color);font-family:var(--paper-font-body1_-_font-family,inherit)}\n*{box-sizing:border-box}ha-card{display:flex;flex-direction:column;max-height:var(--consignas-card-max-height,calc(100dvh - 140px));padding:18px;background:var(--ha-card-background,var(--card-background-color));border-radius:var(--ha-card-border-radius,12px)}\nh2{font-size:20px;margin:0 0 12px;font-weight:600}h3{font-size:16px;margin:18px 0 8px}p{line-height:1.5;margin:8px 0}small,.muted{color:var(--secondary-text-color);line-height:1.5}\n.toolbar,.actions,.nav{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}.nav{border-bottom:1px solid var(--divider-color);padding-bottom:12px}\nbutton,select,input,textarea{font:inherit;color:inherit}button{border:1px solid var(--divider-color);border-radius:8px;padding:10px 12px;min-height:44px;background:var(--secondary-background-color);cursor:pointer}button.primary{background:var(--primary-color);color:var(--text-primary-color,#fff);border-color:transparent}button:disabled{opacity:.5;cursor:default}button.link{border:0;background:none;color:var(--primary-color);padding:4px;text-align:left;overflow-wrap:anywhere;min-height:36px}\nbutton:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible,summary:focus-visible{outline:2px solid var(--primary-color);outline-offset:2px}\n.body{min-height:0;max-height:70vh;overflow:auto;overscroll-behavior:contain;padding:2px}.status{white-space:pre-wrap;overflow-wrap:anywhere}.error{color:var(--error-color,#b00020)}.success{color:var(--success-color,#168039)}\n.metrics{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;margin:14px 0}.metric{min-width:0;padding:12px;background:var(--secondary-background-color);border-radius:10px}.metric strong{display:block;font-size:26px;margin-top:6px;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}.metric small{display:block}\ndl{margin:8px 0}dl>div{padding:7px 0;border-bottom:1px solid var(--divider-color)}dt{font-weight:600;font-size:13px}dd{margin:4px 0;overflow-wrap:anywhere}ul,ol{padding-left:22px}li{margin:6px 0}table{border-collapse:collapse;min-width:100%;font-size:13px}th,td{text-align:left;padding:8px;border-bottom:1px solid var(--divider-color);vertical-align:top}.table{overflow:auto}summary{cursor:pointer;padding:8px 0}\n.technical{font-size:13px;color:var(--secondary-text-color);margin:8px 0}.numeric{white-space:nowrap;font-variant-numeric:tabular-nums}caption{text-align:left;color:var(--secondary-text-color);padding:8px 0}.table td{min-width:100px;max-width:320px;overflow-wrap:break-word}\nlabel.field{display:block;margin:12px 0}label.field>span{display:block;margin-bottom:5px;font-weight:600}input:not([type=checkbox]),textarea,select{width:100%;padding:10px;background:var(--card-background-color);border:1px solid var(--divider-color);border-radius:6px;min-height:44px}input[type=checkbox]{width:20px;height:20px;vertical-align:middle}textarea{resize:vertical;min-height:85px}fieldset{min-width:0;margin:12px 0;padding:12px;border:1px solid var(--divider-color);border-radius:8px}legend{font-weight:600}.row{padding:8px 0;border-bottom:1px solid var(--divider-color)}.sticky{position:sticky;bottom:0;background:var(--card-background-color);padding:10px 0;margin-bottom:0}.search{margin:8px 0}.badge{display:inline-block;border-radius:20px;padding:5px 10px;background:var(--secondary-background-color)}\n@media(max-width:500px){ha-card{padding:12px}.body{max-height:72vh}fieldset{padding:8px}.metric strong{font-size:22px}}\n", a = [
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
], o = [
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
function s(e, t, n = "") {
	let r = document.createElement(e);
	return r.className = n, t !== void 0 && (r.textContent = t), r;
}
function c(e, t, n = "") {
	let r = s("button", e, n);
	return r.type = "button", r.onclick = t, r;
}
function l(e) {
	let t = s("details");
	return t.append(s("summary", e)), t;
}
var u = () => new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Madrid" }).format(/* @__PURE__ */ new Date()), d = (e, t = u()) => (Date.parse(t) - Date.parse(e)) / 864e5, f = (e) => `${e} ${e === 1 ? "día" : "días"}`, p = "<label>Título<input required name=\"title\" maxlength=\"255\"></label><label>Fecha<input type=\"date\" name=\"date\"></label><label>Descripción<textarea required name=\"description\" maxlength=\"10000\"></textarea></label>";
function m() {
	let e = crypto.getRandomValues(/* @__PURE__ */ new Uint8Array(16));
	e[6] = e[6] & 15 | 64, e[8] = e[8] & 63 | 128;
	let t = Array.from(e, (e) => e.toString(16).padStart(2, "0")).join("");
	return `${t.slice(0, 8)}-${t.slice(8, 12)}-${t.slice(12, 16)}-${t.slice(16, 20)}-${t.slice(20)}`;
}
var h = (e, t) => e.querySelector(`[name="${t}"]`).value.trim(), g = (e, t) => Number(h(e, t));
function _(e, t, n) {
	e.insertAdjacentHTML("beforeend", "<label>Gravedad<select name=\"severity\"><option value=\"warning\">Aviso</option><option value=\"error\">Error</option></select></label><label>Abrir incidencia<input name=\"open_incident\" type=\"checkbox\"></label><label>Recuperación (min)<input type=\"number\" min=\"0\" required name=\"recovery_minutes\"></label><label>Título de alerta<input name=\"alert_title\" maxlength=\"255\"></label>"), e.querySelector("[name=severity]").value = String(t.severity), e.querySelector("[name=open_incident]").checked = !!t.open_incident;
	let r = e.querySelector("[name=recovery_minutes]");
	r.max = String(n), r.value = String(t.recovery_minutes ?? 0), e.querySelector("[name=alert_title]").value = String(t.title ?? ""), e.append(c("Quitar regla", () => e.remove()));
}
function v(e) {
	return {
		severity: h(e, "severity"),
		open_incident: e.querySelector("[name=open_incident]").checked,
		recovery_minutes: g(e, "recovery_minutes"),
		title: h(e, "alert_title") || null
	};
}
function y(e, t) {
	let n = s("option", e);
	return n.value = t, n;
}
function b(e, t, n) {
	e.append(y("Selecciona…", ""));
	for (let n of t) e.append(y(n.name, String(n.id)));
	n && (e.value = String(n));
}
function x(e) {
	return {
		temperature_min: h(e, "tmin"),
		temperature_max: h(e, "tmax"),
		humidity_min: h(e, "hmin"),
		humidity_max: h(e, "hmax")
	};
}
var S = "<div class=\"metrics\"><label>°C mín.<input required name=\"tmin\" type=\"number\" step=\"any\"></label><label>°C máx.<input required name=\"tmax\" type=\"number\" step=\"any\"></label><label>% mín.<input required name=\"hmin\" type=\"number\" step=\"any\"></label><label>% máx.<input required name=\"hmax\" type=\"number\" step=\"any\"></label></div>";
function C(e, t) {
	e.querySelector("[name=tmin]").value = t.temperature_min, e.querySelector("[name=tmax]").value = t.temperature_max, e.querySelector("[name=hmin]").value = t.humidity_min, e.querySelector("[name=hmax]").value = t.humidity_max;
}
var w = "<label class=\"field\">Motivo<input name=\"reason\" required maxlength=\"4096\"></label>", T = {
	manual: "Consigna manual",
	automatic: "Consigna automática",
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
function E(e, t) {
	let r = s("section", void 0, "metric");
	return r.append(s("small", e)), t ? r.append(s("strong", `${n(t.temperature_min)}–${n(t.temperature_max)} °C`), s("strong", `${n(t.humidity_min)}–${n(t.humidity_max)} %`)) : r.append(s("p", "Sin consigna", "muted")), r;
}
function D(e, t, n) {
	if (!t.reference_created_on) return;
	let r = e.findIndex((e) => e.id === t.step_id);
	if (r < 0) return;
	let { position: i, duration_days: a } = e[r], o = e.slice(0, r).reduce((e, t) => e + (t.duration_days ?? 0), 0), c = d(t.reference_created_on, n) - o + 1;
	if (c < 1 || a && c > a) return;
	let l = `Etapa ${i} · Día ${c}`;
	if (!a) return s("div", l);
	let u = a - c, p = `${l} de ${a} · ${u === 1 ? "Queda" : "Quedan"} ${f(u)}`, m = s("div", p), h = s("progress");
	return h.max = a, h.value = c, h.setAttribute("aria-label", p), m.append(h), m;
}
var O = class extends HTMLElement {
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
	header = s("header");
	nav = s("div", void 0, "nav");
	notice = s("div", "", "status");
	body = s("div", void 0, "body");
	constructor() {
		super();
		let e = s("div"), t = document.createElement("ha-card");
		this.notice.setAttribute("role", "status"), t.append(this.header, this.nav, this.notice, this.body), e.append(t), this.attachShadow({ mode: "open" }).append(s("style", i), e);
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
		if (this.header.replaceChildren(), this.config.title && this.localName !== "consignas-camera-card" && this.header.append(s("h2", this.config.title)), clearInterval(this.timer), this.page++, this.body.replaceChildren(), this.nav.replaceChildren(), this.notice.replaceChildren(), !this.config.entry_id) {
			this.notice.textContent = "Selecciona la conexión de Consignas en el editor.";
			return;
		}
		this.client = new e(this.ha, this.config.entry_id), this.nav.append(c("Inicio", () => this.open(() => this.home()))), this.navigation(), this.nav.append(c("Actualizar", () => this.open(this.current)));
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
		this.notice.replaceChildren(s("p", "Sin confirmación. Reintenta el mismo envío antes de continuar."), c("Reintentar", () => void this.send(this.pending)));
	}
	async save(e, t, n = "POST") {
		this.pending || await this.send({
			path: e,
			method: n,
			data: {
				...t,
				command_id: m()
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
				this.notice.replaceChildren(s("strong", "Revisa los movimientos afectados"));
				for (let e of i) {
					let t = (e) => `${r(String(e.occurred_on))} · ${e.status === "cancelled" ? "Anulado" : `${n(e.quantity)} piezas → ${this.room(e.destination_id)}`}`;
					this.notice.append(s("p", `#${e.movement_id} · Antes: ${t(e.before)}. Después: ${t(e.after)}.`));
				}
				this.notice.append(c("Confirmar cambios", () => void this.send({
					...e,
					data: {
						...e.data,
						reviewed_changes: t
					}
				}), "primary"), c("Volver", () => this.body.childElementCount ? this.notice.replaceChildren() : this.open(() => this.home())));
				return;
			}
			this.busy = !1;
			let l = e.path.match(/^\/chambers\/(\d+)\/manual-/);
			l ? this.open(() => this.cameras(this.rooms.find((e) => e.id === Number(l[1]))?.code), "Guardado.") : e.path.startsWith("/lot-registrations") ? this.open(() => this.registrations(), "Guardado.") : this.open(this.current, "Guardado.");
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
		return this.rooms.filter((e) => e.kind === "chamber" && e.code !== "villarroya-01-01-102");
	}
	async receive() {
		let e = s("form");
		e.innerHTML = `<label class="field">Lote<input required name="code" maxlength="255"></label><label class="field">Piezas<input required name="quantity" inputmode="numeric" pattern="[1-9][0-9]*"></label><label class="field">Entrada en 102<input type="date" name="date" required></label><p>El lote quedará en la 102. A partir de los 15 días podrás repartirlo desde su ficha en Lotes.</p>${w}<button class="primary">Registrar lote</button>`;
		let t = e.querySelector("[name=date]");
		return t.value = t.max = u(), e.onsubmit = (n) => {
			n.preventDefault(), this.save("/lots", {
				code: h(e, "code"),
				quantity: h(e, "quantity"),
				occurred_on: t.value,
				reason: h(e, "reason")
			});
		}, e;
	}
	async registrations(e) {
		let t = s("div"), n = await this.client.get("/lot-registrations", e ? { before: e } : {});
		t.append(c("Nuevo registro histórico", () => this.open(() => this.record())));
		for (let e of n.data) e.status === "pending" && t.append(s("p"), c(e.code || `Borrador ${e.registration_id}`, () => this.open(() => this.record(e.registration_id))));
		return n.next_before && t.append(c("Anteriores", () => this.open(() => this.registrations(n.next_before)))), t;
	}
	async record(e) {
		this.rooms = await this.client.list("/chambers");
		let t = e ? `/lot-registrations/${e}` : "/lot-registrations", n = e ? await this.client.get(t) : void 0, r = n?.content || {}, i = s("form");
		i.innerHTML = "<h3>Registro histórico</h3><label>Lote<input name=\"code\"></label><label>Piezas<input name=\"quantity\" inputmode=\"numeric\"></label><label>Entrada en 102<input type=\"date\" name=\"received_on\"></label><label>Destino tras 15 días<select name=\"destination\"></select></label><label>Información pendiente<textarea name=\"pending\"></textarea></label>";
		for (let e of [
			"code",
			"quantity",
			"received_on",
			"pending"
		]) i.querySelector(`[name=${e}]`).value = String(r[e] ?? "");
		b(i.querySelector("select"), this.destinations, Number(r.destination_id));
		let a = s("div"), o = (e = {}) => {
			let t = s("fieldset");
			t.innerHTML = "<legend>Movimiento</legend><label>Origen<select name=\"input\"></select></label><label>Piezas<input name=\"quantity\"></label><label>Destino<select name=\"destination\"></select></label><label>Fecha<input type=\"date\" name=\"date\"></label><label><input type=\"checkbox\"> Posición confirmada tras un periodo desconocido</label>";
			let n = t.querySelector("select");
			n.append(y("Después de 102", "intake"));
			for (let e = 1; e <= a.children.length; e++) n.append(y(`Traslado ${e}`, `${e}:moved`), y(`Resto ${e}`, `${e}:remainder`));
			n.value = String(e.input ?? "intake"), b(t.querySelector("[name=destination]"), this.rooms, Number(e.destination_id)), t.querySelector("[name=quantity]").value = String(e.quantity ?? ""), t.querySelector("[name=date]").value = String(e.occurred_on ?? ""), t.querySelector("[type=checkbox]").checked = !!e.position_confirmation, a.append(t);
		};
		for (let e of r.movements || []) o(e);
		let l = this.gaps(r.gaps || []);
		i.append(a, c("Añadir movimiento", () => o()), c("Quitar último", () => a.lastElementChild?.remove()), l), i.insertAdjacentHTML("beforeend", `<p><label><input type="checkbox" name="confirmed"> Distribución actual comprobada</label></p>${w}<button class="primary">Guardar borrador</button>`);
		let u = i.querySelector("[name=confirmed]");
		u.checked = !!r.current_confirmed, i.onsubmit = (r) => {
			r.preventDefault(), this.save(t, {
				expected_revision: n?.revision || 0,
				reason: h(i, "reason"),
				document: {
					code: h(i, "code") || null,
					quantity: h(i, "quantity") || null,
					received_on: h(i, "received_on") || null,
					destination_id: g(i, "destination") || null,
					pending: h(i, "pending") || null,
					current_confirmed: u.checked,
					gaps: this.readGaps(l),
					movements: Array.from(a.children, (e) => ({
						input: h(e, "input"),
						destination_id: g(e, "destination") || null,
						quantity: h(e, "quantity") || null,
						occurred_on: h(e, "date") || null,
						position_confirmation: e.querySelector("[type=checkbox]").checked
					}))
				}
			}, e ? "PATCH" : "POST");
		};
		let d = s("div");
		if (d.append(i), n && r.current_confirmed && n.status === "pending") {
			let e = c(`Publicar revisión ${n.revision}`, () => void this.save(`${t}/publication`, {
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
		let t = s("div"), n = (e) => {
			let n = s("fieldset");
			n.innerHTML = "<legend>Periodo desconocido</legend><label>Desde<input required type=\"date\" name=\"from\"></label><label>Hasta<input required type=\"date\" name=\"to\"></label>", n.querySelector("[name=from]").value = e?.from || "", n.querySelector("[name=to]").value = e?.to || "", n.append(c("Eliminar periodo", () => n.remove())), t.append(n);
		};
		return t.append(c("Añadir periodo desconocido", () => n())), e.forEach(n), t;
	}
	readGaps(e) {
		return Array.from(e.querySelectorAll("fieldset"), (e) => ({
			from: h(e, "from"),
			to: h(e, "to")
		}));
	}
	async lotList() {
		let [, e] = await Promise.all([this.catalogue(), this.client.get("/occupancy")]), t = /* @__PURE__ */ new Map();
		for (let n of e.chambers) for (let e of n.lots) e.intake?.destination_id === null && t.set(e.id, e.intake.due_on);
		let i = s("div");
		i.append(c("Recibir lote", () => this.open(() => this.receive())), c("Datos pendientes", () => this.open(() => this.registrations()))), this.lots.length || i.append(s("p", "Sin lotes"));
		for (let e of [...this.lots].reverse().sort((e, n) => Number(t.has(n.id)) - Number(t.has(e.id)))) {
			let a = s("div", void 0, "row");
			a.append(c(e.code, () => this.open(() => this.lot(e.id)), "link"), s("p", `${n(e.initial_quantity)} piezas · ${r(e.created_on)} · ${d(e.created_on)} días`));
			let o = t.get(e.id);
			o && a.append(s("strong", o <= u() ? "Reparto pendiente en 102" : `Reparto disponible el ${r(o)}`)), i.append(a);
		}
		return i;
	}
	async lot(e) {
		await this.catalogue();
		let t = `/lots/${e}`, [i, a] = await Promise.all([this.client.get(t), this.client.get(t + "/route")]), o = s("div"), { data: f, intake: p, history_knowledge: m } = i;
		o.append(s("h3", f.code), s("p", `${n(f.initial_quantity)} piezas · ${d(f.created_on)} días desde ${r(f.created_on)}`)), p && o.append(s("p", `102 · ${r(p.received_on)}` + (p.destination_id ? ` → ${this.room(p.destination_id)} · ${r(p.due_on)}` : p.pending_portion_id ? ` · Reparto disponible desde el ${r(p.due_on)}` : " · Reparto registrado")));
		let _ = l("Corregir lote"), v = s("form");
		if (v.innerHTML = `<label>Código<input required name="code"></label>${w}<button>Corregir código</button>`, v.querySelector("input").value = f.code, v.onsubmit = (e) => {
			e.preventDefault(), this.save(t, {
				code: h(v, "code"),
				reason: h(v, "reason"),
				expected_revision: f.revision,
				expected_route_revision: i.route_revision
			}, "PATCH");
		}, _.append(v), p) {
			let e = s("form");
			e.innerHTML = `<label>Entrada en 102<input type="date" required name="date"></label>${p.destination_id ? "<label>Destino<select required name=\"destination\"></select></label>" : ""}${w}<button>Corregir recepción</button>`, e.querySelector("input").value = p.received_on, p.destination_id && b(e.querySelector("select"), this.destinations, p.destination_id), e.onsubmit = (n) => {
				n.preventDefault(), this.save(t + "/intake", {
					received_on: h(e, "date"),
					...p.destination_id ? { destination_id: g(e, "destination") } : {},
					reason: h(e, "reason"),
					expected_revision: p.revision,
					expected_route_revision: i.route_revision
				}, "PATCH");
			}, _.append(e);
			let n = s("form"), r = this.gaps(m.gaps);
			n.append(r), n.insertAdjacentHTML("beforeend", `${w}<button>Guardar periodos desconocidos</button>`), n.onsubmit = (e) => {
				e.preventDefault(), this.save(t + "/history-knowledge", {
					expected_revision: m.revision,
					gaps: this.readGaps(r),
					reason: h(n, "reason")
				}, "PATCH");
			}, _.append(n);
		}
		o.append(_, s("h3", "Distribución actual"));
		let y = 0;
		do {
			let e = await this.client.get(t + "/portions", y ? { after: y } : {});
			for (let t of e.data) o.append(s("p", `${this.room(t.chamber_id)} · ${n(t.quantity)} piezas · ${r(t.occurred_on)}${t.finished ? "" : ` · ${d(t.occurred_on)} días`}`)), t.finished || (p?.pending_portion_id === t.id ? p.due_on <= u() ? o.append(this.distribute(t, i.route_revision, p.due_on)) : o.append(s("p", `Podrás repartir estas piezas el ${r(p.due_on)}.`)) : p?.status !== "pending" && o.append(this.move(t), this.distribute(t, i.route_revision)));
			y = e.next_after;
		} while (y);
		o.append(s("h3", "Recorrido"));
		for (let e of a.movements) {
			let t = l(`${r(e.occurred_on)} · ${e.status === "cancelled" ? "Anulado" : `${n(e.quantity)} → ${this.room(e.destination_id)}`}`);
			e.movement_id === p?.movement_id ? t.append(s("p", "Traslado de 102. Para cambiarlo, corrige la recepción.")) : t.append(this.correct(e, a.route_revision)), o.append(t);
		}
		let x = l("Anotar incidencia"), S = s("form");
		S.innerHTML = "<label>Hecho<textarea required name=\"description\" maxlength=\"10000\"></textarea></label><label>Fecha<input type=\"date\" required name=\"date\"></label><button>Registrar</button>";
		let C = S.querySelector("[name=date]");
		return C.value = C.max = u(), S.onsubmit = (t) => {
			t.preventDefault(), this.save("/incidents", {
				lot_id: e,
				title: Array.from(h(S, "description").split("\n")[0]).slice(0, 255).join(""),
				description: h(S, "description"),
				occurred_on: h(S, "date") || null
			});
		}, x.append(S), o.append(x, c("Incidencias del lote", () => this.open(() => this.incidents(e)))), o;
	}
	distribute(e, t, r) {
		let i = l("Repartir entre cámaras"), a = s("form"), o = s("div"), d = this.rooms.filter((t) => t.kind === "chamber" && t.id !== e.chamber_id), f = BigInt(e.quantity.split(".")[0]), p = s("output", "", "field"), m = c("Añadir cámara", () => D()), _ = s("button", "Registrar reparto", "primary");
		a.innerHTML = "<label>Fecha del reparto<input type=\"date\" name=\"date\" required></label>";
		let v = a.querySelector("input");
		v.value = v.max = u(), v.min = r && r > e.occurred_on ? r : e.occurred_on, a.append(o, m, p), a.insertAdjacentHTML("beforeend", `<label>Referencia en origen si hay empate<select name="reference"></select></label>${w}`);
		let y = a.querySelector("[name=reference]"), x = !1, S = !1;
		a.append(_);
		let C = () => Array.from(o.children, (e) => ({
			destination_id: g(e, "destination"),
			quantity: h(e, "quantity")
		})), T = (e) => /^[1-9]\d*$/.test(e) ? BigInt(e) : 0n;
		function E() {
			let e = C(), t = e.reduce((e, t) => e + T(t.quantity), 0n), r = e.map((e) => e.destination_id).filter(Boolean), i = new Set(r).size !== r.length, a = f - t;
			return p.textContent = i ? "Elige una cámara distinta en cada fila." : a < 0n ? `Sobran ${n(-a)} piezas en el reparto.` : `${n(t)} salen · ${n(a)} quedan en origen`, _.disabled = S || i || a < 0n || !e.length || e.some((e) => !e.destination_id || !T(e.quantity)), y.required = a === 0n && y.options.length > 0, y.parentElement.hidden = !y.required, m.disabled = e.length >= d.length, a;
		}
		function D() {
			let e = E(), t = s("fieldset");
			t.innerHTML = "<label>Cámara<select name=\"destination\" required></select></label><label>Piezas<input name=\"quantity\" required inputmode=\"numeric\" maxlength=\"80\" pattern=\"[1-9][0-9]*\"></label>", b(t.querySelector("select"), d), t.querySelector("input").value = e > 0n ? String(e) : "", t.append(c("Quitar cámara", () => {
				t.remove(), E();
			})), o.append(t), E();
		}
		return D(), a.oninput = E, a.onchange = E, a.onsubmit = async (n) => {
			n.preventDefault();
			let r = E();
			if (!_.disabled) {
				if (r === 0n && !x) {
					S = !0, E();
					try {
						let t = await this.client.get(`/lot-portions/${e.id}/departure-reference-choices`);
						t.length && b(y, t.map((e) => ({
							id: e,
							name: this.lots.find((t) => t.id === e)?.code ?? `Lote #${e}`
						}))), x = !0;
					} catch (e) {
						this.notice.textContent = String(e);
						return;
					} finally {
						S = !1, r = E();
					}
				}
				a.isConnected && !_.disabled && a.reportValidity() && this.save(`/lot-portions/${e.id}/distributions`, {
					expected_route_revision: t,
					occurred_on: v.value,
					allocations: C(),
					next_reference_lot_id: r === 0n && Number(y.value) || null,
					reason: h(a, "reason")
				});
			}
		}, i.append(a), i;
	}
	move(e) {
		let t = l("Trasladar"), r = s("form");
		r.innerHTML = `<label>Piezas<input required inputmode="numeric" pattern="[0-9]+" name="quantity"></label><label>Destino<select required name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><details><summary>Referencia</summary><label>Nuevo lote de referencia<select name="reference"></select></label></details>${w}<output class="field"></output><button class="primary">Trasladar</button>`, r.querySelector("input").value = e.quantity.split(".")[0];
		let i = r.querySelector("[name=date]");
		i.value = i.max = u(), i.min = e.occurred_on;
		let a = r.querySelector("[name=quantity]"), o = r.querySelector("output");
		return a.oninput = () => {
			let t = a.value.trim(), r = BigInt(e.quantity.split(".")[0]), i = /^\d+$/.test(t) ? BigInt(t) : 0n, s = i > 0n && i <= r;
			a.setCustomValidity(s ? "" : `Entre 1 y ${n(r)} piezas`), o.textContent = s ? `${n(i)} salen · ${n(r - i)} quedan` : "";
		}, a.dispatchEvent(new Event("input")), b(r.querySelector("select"), this.rooms.filter((t) => t.id !== e.chamber_id)), b(r.querySelector("[name=reference]"), this.lots.map((e) => ({
			id: e.id,
			name: e.code
		}))), r.onsubmit = (t) => {
			t.preventDefault(), this.save(`/lot-portions/${e.id}/movements`, {
				quantity: h(r, "quantity"),
				destination_id: g(r, "destination"),
				occurred_on: h(r, "date"),
				reason: h(r, "reason"),
				next_reference_lot_id: g(r, "reference") || null
			});
		}, t.append(r), t;
	}
	correct(e, t) {
		let n = s("form");
		return n.innerHTML = `<label>Piezas<input name="quantity"></label><label>Destino<select name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><label><input type="checkbox"> Anular registro</label>${w}<button>Corregir movimiento</button>`, n.querySelector("input").value = e.quantity || "", b(n.querySelector("select"), this.rooms, e.destination_id), n.querySelector("[name=date]").value = e.occurred_on, n.querySelector("[name=date]").max = u(), n.onsubmit = (r) => {
			r.preventDefault();
			let i = n.querySelector("[type=checkbox]").checked;
			this.save(`/movements/${e.movement_id}`, {
				expected_revision: e.revision,
				expected_route_revision: t,
				occurred_on: h(n, "date"),
				reason: h(n, "reason"),
				...i ? { status: "cancelled" } : {
					status: "corrected",
					quantity: h(n, "quantity"),
					destination_id: g(n, "destination")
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
		let n = s("div");
		for (let e of t) {
			let t = s("div", void 0, "row");
			t.append(c(e.name, () => this.open(() => this.cameras(e.code)), "link")), n.append(t);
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
			a.push(d(e.occurred_on, n));
		}
		if (!a.length) return;
		let o = Math.min(...a), s = Math.max(...a);
		return o === s ? f(o) : `${o}–${s} días`;
	}
	async camera(e) {
		let t = s("div"), i = `/chambers/${e.id}`, a = await this.client.get(i + "/setpoint"), { state: o, on: l } = a, [u, p, m] = await Promise.all([
			o.mode === "manual" && o.active_manual_id ? this.client.get(i + "/manual-setpoints", { manual_id: o.active_manual_id }).then(({ data: e }) => e.find((e) => e.id === o.active_manual_id && !e.ending)).catch(() => void 0) : void 0,
			o.step_id ? this.client.get(i + "/plan", { on: l }).then(({ current_version: e }) => D(e?.steps ?? [], o, l)).catch(() => void 0) : void 0,
			Promise.all(o.participants.map((t) => this.stay(t, e.id, l).catch(() => void 0)))
		]);
		this.config.chamber_code || t.append(s("h3", e.name));
		let g = s("h3", T[o.mode] || o.mode, "badge");
		if (o.mode === "automatic" || o.mode === "manual") {
			let e = document.createElement("ha-icon");
			e.setAttribute("icon", o.mode === "automatic" ? "mdi:autorenew" : "mdi:hand-back-right-outline"), e.setAttribute("aria-hidden", "true"), e.style.color = o.mode === "automatic" ? "var(--success-color)" : "var(--warning-color)", g.prepend(e, " ");
		}
		if (u && g.append(` · ${f(d(u.starts_on, l))}`), t.append(g), o.applied || o.nominal) {
			let e = s("div", void 0, "metrics");
			e.append(E("Aplicada", o.applied), E("Según el plan", o.nominal)), t.append(e);
		}
		p && t.append(p), o.mode === "manual" && t.append(s("p", `Motivo: ${u?.reason || "no disponible"}`, "status")), o.next_stage_on && t.append(s("p", `Siguiente etapa: ${r(o.next_stage_on)}`));
		let _ = o.participants.reduce((e, t) => e + BigInt(t.quantity.split(".")[0]), 0n), v = o.participants.length;
		t.append(s("h3", `${n(_)} piezas · ${v} ${v === 1 ? "lote" : "lotes"}`));
		for (let [e, r] of o.participants.entries()) {
			let i = [
				this.lots.find((e) => e.id === r.lot_id)?.code || r.lot_id,
				`${n(r.quantity)} piezas`,
				m[e]
			];
			r.lot_id === o.reference_lot_id && i.push("Referencia"), t.append(c(i.filter(Boolean).join(" · "), () => this.open(() => this.lot(r.lot_id)), "link"), s("br"));
		}
		let y = s("div", void 0, "actions");
		return y.append(c("Reglas de cámara", () => this.open(() => this.chamberRules(e))), c("Alertas de cámara", () => this.open(() => this.alerts(!0, void 0, e.id)))), e.kind === "chamber" && y.append(c("Plan de la cámara", () => this.open(() => this.plan(e))), c(o.applied ? "Ajustar consigna" : "Registrar consigna pasada", () => this.open(async () => {
			let e = s("form");
			e.innerHTML = `<h3>Consigna manual</h3><label>Inicio<input name="starts_on" type="date" required></label>
                            <label>Retirada (opcional)<input name="ends_on" type="date"></label>
                            <p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid. Sin retirada, el ajuste termina al cambiar la etapa, el plan, la referencia o la consigna.</p>
                            ${S}${w}<button class="primary">Aplicar</button>`;
			let t = e.querySelector("[name=starts_on]"), n = e.querySelector("[name=ends_on]");
			return t.max = n.max = l, o.applied && (t.value = l, C(e, o.applied)), e.oninput = () => n.setCustomValidity(""), e.onsubmit = (r) => {
				r.preventDefault(), n.value && n.value <= t.value ? (n.setCustomValidity("La retirada debe ser posterior al inicio."), n.reportValidity()) : this.save(i + "/manual-setpoints", {
					starts_on: t.value,
					...n.value ? { ends_on: n.value } : {},
					limits: x(e),
					reason: h(e, "reason"),
					expected_revision: a.revision
				});
			}, e;
		})), c("Retirar ajuste", () => this.open(() => this.withdrawals(i, l, a.revision)))), t.append(y), t;
	}
	async withdrawals(e, t, n, i) {
		let a = await this.client.get(e + "/manual-setpoints", {
			...i ? { before: i } : {},
			limit: 25
		}), o = s("div");
		o.append(s("h3", "Retirar ajuste")), a.data.length || o.append(s("p", "No hay consignas manuales registradas."));
		for (let i of a.data) {
			let a = i.ending ? r(String(i.ending.effective_on)) : "vigente", l = `#${i.id} · ${r(i.starts_on)} → ${a} · ${i.reason}`;
			o.append(c(l, () => this.open(async () => {
				let r = s("form");
				r.innerHTML = `<label>Fecha de retirada<input name="ends_on" type="date" required></label><p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid.</p>${w}<button class="primary">Confirmar retirada</button>`, r.prepend(s("h3", l));
				let a = r.querySelector("[name=ends_on]");
				return a.min = i.starts_on, a.max = i.ending ? String(i.ending.effective_on) : t, i.ending || (a.value = t), r.onsubmit = (t) => {
					t.preventDefault(), this.save(e + "/manual-setpoint-withdrawals", {
						manual_id: i.id,
						ends_on: a.value,
						reason: h(r, "reason"),
						expected_revision: n
					});
				}, r;
			})));
		}
		return a.next_before && o.append(c("Anteriores", () => this.open(() => this.withdrawals(e, t, n, a.next_before)))), o;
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
		let l = n[0], u = s("form"), d = s("div");
		u.append(s("h3", `${e.name} · Reglas de cámara`), s("p", l ? `Versión ${l.revision} desde ${this.time(l.effective_at)}` : "Sin versión publicada"), s("p", "Se aplican también sin lotes. La publicación sustituye todas las reglas desde el próximo corte de cinco minutos. Para desactivarlas, quítalas y publica."));
		let f = {
			above: "Por encima",
			below: "Por debajo",
			outside: "Fuera del intervalo",
			missing: "Sin datos válidos",
			invalid: "Muestras inválidas"
		}, p = (e) => {
			let t = s("fieldset");
			t.innerHTML = "<label>Clave<input name=\"key\" required maxlength=\"80\" pattern=\"[A-Za-z0-9_\\-]+\"></label>\n                <label>Magnitud<select name=\"metric\"><option value=\"temperature\">Temperatura</option><option value=\"humidity\">Humedad</option></select></label>\n                <label>Sensor<select name=\"sensor_id\"></select></label><label>Condición<select required name=\"condition\"></select></label>\n                <label>Mínimo<input name=\"minimum\" type=\"number\" step=\"any\"></label><label>Máximo<input name=\"maximum\" type=\"number\" step=\"any\"></label>\n                <label>Duración (min)<input name=\"duration_minutes\" type=\"number\" min=\"1\" required></label>\n                <label>Ventana móvil (min, vacía para continua)<input name=\"window_minutes\" type=\"number\" min=\"1\"></label>";
			let n = t.querySelector("[name=condition]");
			for (let e of r.conditions) n.append(y(f[e.key] ?? e.key, e.key));
			let a = t.querySelector("[name=sensor_id]");
			a.append(y("Todos los de esta magnitud", ""));
			for (let e of i) a.append(y(e.name, String(e.id)));
			e.sensor_id && !i.some((t) => t.id === e.sensor_id) && a.append(y(`#${e.sensor_id} · Sin asignación actual`, String(e.sensor_id)));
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
					e.disabled = !!n && n.metric !== h(t, "metric");
				}
				a.selectedOptions[0]?.disabled && (a.value = "");
			};
			n.onchange = o, t.querySelector("[name=metric]").onchange = o, o(), _(t, e.response, r.max_duration_minutes), d.append(t);
		};
		for (let e of l?.rules ?? []) p(e);
		u.append(d, c("Añadir regla", () => p({
			metric: "temperature",
			condition: "missing",
			response: {
				severity: "warning",
				open_incident: !1
			}
		}))), u.insertAdjacentHTML("beforeend", `${w}<button class="primary">Publicar reglas</button>`), u.onsubmit = (e) => {
			e.preventDefault();
			let n = Array.from(d.children, (e) => {
				let t = (t) => e.querySelector(`[name=${t}]`).disabled ? null : h(e, t);
				return {
					key: h(e, "key"),
					metric: h(e, "metric"),
					sensor_id: g(e, "sensor_id") || null,
					condition: h(e, "condition"),
					minimum: t("minimum"),
					maximum: t("maximum"),
					duration_minutes: g(e, "duration_minutes"),
					window_minutes: g(e, "window_minutes") || null,
					response: v(e)
				};
			});
			this.save(t, {
				expected_revision: l?.revision ?? 0,
				reason: h(u, "reason"),
				rules: n
			});
		}, u.append(s("h3", "Calidad de captura · 24 h"));
		for (let e of i) u.append(c(e.name, () => this.open(() => this.quality(e))));
		return u;
	}
	async quality(e) {
		let t = s("div"), { data: n } = await this.client.get(`/sensors/${e.id}/quality`);
		t.append(s("h3", `${e.name} · Calidad de captura · 24 h`));
		let r = {
			missing: "Sin muestras",
			invalid: "Sin valores válidos",
			mixed: "Muestras válidas e inválidas"
		};
		n.length || t.append(s("p", "Sin problemas de captura"));
		for (let e of n) t.append(s("p", `${r[e.reason] ?? e.reason} · ${this.time(e.from)} – ${this.time(e.to)} · ${e.windows} intervalos`));
		return t;
	}
	async plan(e) {
		let t = `/chambers/${e.id}/plan`, [{ plan: n, current_version: r }, i] = await Promise.all([this.client.get(t), this.client.get("/alert-conditions")]), a = s("form");
		a.innerHTML = "<label>Título<input name=\"title\" required></label><p>Duración en días. Deja vacía solo la última etapa.</p>", a.querySelector("input").value = r?.title || e.name;
		let o = s("div"), u = (e) => {
			let t = s("fieldset");
			t.innerHTML = `<label>Etapa<input required name="name"></label><label>Días<input type="number" min="1" name="days"></label>${S}`, e && (t.querySelector("input").value = e.name, t.querySelector("[name=days]").value = String(e.duration_days || ""), C(t, e));
			let n = l("Reglas de alertas");
			n.open = !0;
			let r = (e) => {
				let t = s("fieldset");
				t.innerHTML = "<select aria-label=\"Magnitud\" name=\"metric\"><option value=\"temperature\">Temperatura</option><option value=\"humidity\">Humedad</option></select><select name=\"mode\" aria-label=\"Modo\"><option value=\"continuous\">Continua</option><option value=\"cumulative\">Acumulada</option></select><label>Tolerancia inferior<input name=\"permitted_below\" required></label><label>Tolerancia superior<input name=\"permitted_above\" required></label><label>Horas<input name=\"duration_hours\" required></label><label>Ventana en horas (acumulada)<input name=\"window_hours\"></label>";
				for (let n of t.querySelectorAll("[name]")) n.value = String(e[n.name] ?? "");
				_(t, e.response, i.max_duration_minutes), n.append(t);
			};
			for (let t of e ? e.rules : i.plan_rules) r(t);
			n.append(c("Añadir regla", () => r(i.plan_rules[0]))), t.append(n, c("Quitar etapa", () => t.remove())), o.append(t);
		};
		r ? r.steps.forEach(u) : u(), a.append(o, c("Añadir etapa", () => u())), a.insertAdjacentHTML("beforeend", `${w}<button class="primary">Publicar versión</button>`), a.onsubmit = (e) => {
			e.preventDefault();
			let i = Array.from(o.children, (e) => ({
				name: h(e, "name"),
				duration_days: g(e, "days") || null,
				...x(e),
				rules: Array.from(e.querySelectorAll("details fieldset"), (e) => ({
					metric: h(e, "metric"),
					mode: h(e, "mode"),
					permitted_below: h(e, "permitted_below"),
					permitted_above: h(e, "permitted_above"),
					duration_hours: h(e, "duration_hours"),
					window_hours: h(e, "mode") === "cumulative" && h(e, "window_hours") || null,
					response: v(e)
				}))
			}));
			this.save(n ? `/plans/${n.id}/versions` : t, {
				title: h(a, "title"),
				steps: i,
				reason: h(a, "reason"),
				...n ? { expected_revision: r.revision } : {}
			});
		};
		let d = s("div");
		if (d.append(s("h3", `${e.name} · ${r ? `Versión ${r.revision}` : "Nuevo plan"}`)), !n) {
			let e = await this.client.list("/plans");
			if (e.length) {
				let n = s("form");
				n.innerHTML = `<label>Copiar plan<select required name="source"></select></label>${w}<button>Copiar y aplicar</button>`, b(n.querySelector("select"), e), n.onsubmit = (e) => {
					e.preventDefault(), this.save(t, {
						source_plan_id: g(n, "source"),
						reason: h(n, "reason")
					});
				}, d.append(n);
			}
		}
		return d.append(a), d;
	}
	incidentRow(e) {
		let t = s("div", void 0, "row");
		t.append(c(e.title, () => this.open(() => this.incident(e.id)), "link"));
		let n = [
			e.occurred_on ? r(e.occurred_on) : "",
			e.chamber_id ? this.room(e.chamber_id) : "",
			e.lots?.map((e) => e.code).join(", ")
		].filter(Boolean);
		n.length && t.append(s("p", n.join(" · ")));
		let i = [
			e.fact_status === "recorded" ? "" : T[e.fact_status] || e.fact_status,
			T[e.status] || e.status,
			e.new_evidence_since_closure ? "Evidencia nueva" : ""
		].filter(Boolean);
		return t.append(s("small", i.join(" · "))), t;
	}
	async attention(e, t = 6) {
		let n = s("div"), r = a.filter(([e]) => !["attention", "all"].includes(e)), i = await Promise.all(r.map(async ([n, r, i]) => ({
			key: n,
			label: r,
			page: await this.client.get("/incidents", {
				...i,
				...e ? { lot_id: e } : {},
				limit: t
			})
		}))), o = /* @__PURE__ */ new Map();
		for (let { page: e } of i) for (let t of e.data) o.set(t.id, t);
		for (let e of [...o.values()].sort((e, t) => t.id - e.id)) n.append(this.incidentRow(e));
		o.size || n.append(s("p", "Sin incidencias que atender"));
		for (let { key: t, label: r, page: a } of i) a.next_before && n.append(c(`Más · ${r}`, () => this.open(() => this.incidents(e, void 0, t))));
		return n;
	}
	async alerts(e = !0, t, n) {
		let r = s("div"), i = await this.client.get("/alerts", {
			active: e,
			...t ? { before: t } : {},
			...n ? { chamber_id: n } : {}
		});
		r.append(s("h3", e ? "Alertas activas" : "Alertas finalizadas"), c(e ? "Ver finalizadas" : "Ver activas", () => this.open(() => this.alerts(!e, void 0, n)))), i.data.length || r.append(s("p", "Sin alertas"));
		for (let e of i.data) {
			let t = s("div");
			t.append(c(`${e.severity === "warning" ? "Aviso" : "Error"} · ${e.title}`, () => this.open(() => this.alert(e.id)), "link"), s("p", `${this.room(e.chamber_id)} · ${this.time(e.threshold_at)}`)), e.incident_id && t.append(c("Ver incidencia", () => this.open(() => this.incident(e.incident_id)))), r.append(t);
		}
		return i.next_before && r.append(c("Anteriores", () => this.open(() => this.alerts(e, i.next_before, n)))), r;
	}
	async alert(e, t) {
		let n = s("div"), r = `/alerts/${e}`, [i, a] = await Promise.all([this.client.get(r), this.client.get(r + "/measurements", t ? { before: t } : {})]), o = i.details, l = (e) => (Number(e) / 6e7).toLocaleString("es-ES", { maximumFractionDigits: 2 });
		n.append(s("h3", String(o.title)), s("p", `Inicio: ${this.time(i.starts_at)} · Umbral: ${this.time(i.threshold_at)}`), s("p", `${i.active ? "Evaluada hasta" : "Fin"}: ${this.time(i.ends_at)}`), s("p", `${i.condition === "missing" ? "Sin datos válidos" : "Condición observada"}: ${l(o.measured_microseconds)} min · Desconocido: ${l(o.unknown_microseconds)} min`)), i.incident_id && n.append(c("Ver incidencia", () => this.open(() => this.incident(i.incident_id)))), n.append(s("h3", "Mediciones actuales del periodo")), a.data.length || n.append(s("p", "Sin mediciones"));
		for (let e of a.data) n.append(s("p", `#${e.sensor_id} · ${this.time(String(e.starts_at))} · ${e.mean ?? "—"} ${e.unit} · ${e.lane === "live" ? "Directa" : "Recorder"}`));
		return a.next_before && n.append(c("Más mediciones", () => this.open(() => this.alert(e, a.next_before)))), n;
	}
	async incidents(e, t, n = "attention") {
		this.rooms.length || (this.rooms = await this.client.list("/chambers"));
		let r = s("div"), i = s("div", void 0, "toolbar");
		for (let [t, r] of a) {
			let a = c(r, () => this.open(() => this.incidents(e, void 0, t)), t === n ? "primary" : "");
			a.setAttribute("aria-pressed", String(t === n)), i.append(a);
		}
		if (r.append(i), n === "attention") return r.append(await this.attention(e)), r;
		let o = await this.client.get("/incidents", {
			...a.find(([e]) => e === n)[2],
			...e ? { lot_id: e } : {},
			...t ? { before: t } : {}
		});
		o.data.length || r.append(s("p", "Sin incidencias"));
		for (let e of o.data) r.append(this.incidentRow(e));
		return o.next_before && r.append(c("Anteriores", () => this.open(() => this.incidents(e, o.next_before, n)))), r;
	}
	async incident(e, t) {
		let n = s("div"), i = `/incidents/${e}`, [{ data: a }, o] = await Promise.all([this.client.get(i), this.client.get(i + "/actions", {
			view: "current",
			...t ? { before: t } : {}
		})]);
		if (n.append(s("h3", a.title), s("p", a.description), s("p", T[a.fact_status] || a.fact_status)), a.lots?.length && n.append(s("p", `Lotes: ${a.lots.map((e) => e.code).join(", ")}`)), a.new_evidence_since_closure && n.append(s("strong", "Nuevos datos tras el cierre")), a.deviation) {
			let e = a.deviation;
			n.append(s("p", `Inicio: ${this.time(e.starts_at)} · Umbral alcanzado: ${this.time(e.threshold_at)}`), s("p", `${e.active ? "Evaluada hasta" : "Fin"}: ${this.time(e.ends_at)}`));
		} else a.occurred_on && n.append(s("p", r(a.occurred_on)));
		if (a.origin === "manual") {
			let e = l("Corregir anotación"), t = s("form");
			t.innerHTML = `${p}<button>Guardar corrección</button>`, t.querySelector("[name=title]").value = a.title, t.querySelector("[name=date]").value = a.occurred_on ?? "", t.querySelector("textarea").value = a.description, t.onsubmit = (e) => {
				e.preventDefault(), this.save(i, {
					title: h(t, "title"),
					description: h(t, "description"),
					occurred_on: h(t, "date") || null,
					expected_revision: a.revision
				}, "PATCH");
			}, e.append(t), n.append(e);
		}
		let u = s("form");
		u.innerHTML = "<label>Estado<select name=\"status\"><option value=\"open\">Abierta</option><option value=\"following\">En seguimiento</option><option value=\"closed\">Cerrada</option></select></label><button>Guardar estado</button>", u.querySelector("select").value = a.status, u.onsubmit = (e) => {
			e.preventDefault(), this.save(i + "/management", {
				status: h(u, "status"),
				expected_revision: a.revision
			}, "PATCH");
		}, n.append(u, s("h3", "Actuaciones"));
		for (let e of o.data) {
			let t = l(String(e.description)), r = s("form");
			r.innerHTML = "<label>Descripción<textarea required name=\"description\"></textarea></label><button>Corregir actuación</button>", r.querySelector("textarea").value = String(e.description), r.onsubmit = (t) => {
				t.preventDefault(), this.save(`${i}/actions/${e.action_id}`, {
					description: h(r, "description"),
					expected_revision: e.revision
				}, "PATCH");
			}, t.append(r), n.append(t);
		}
		let d = o.next_before;
		d && n.append(c("Actuaciones anteriores", () => this.open(() => this.incident(e, d))));
		let f = s("form");
		return f.innerHTML = "<label>Nueva actuación<textarea name=\"description\" required></textarea></label><button class=\"primary\">Anotar</button>", f.onsubmit = (e) => {
			e.preventDefault(), this.save(i + "/actions", { description: h(f, "description") });
		}, n.append(f), n;
	}
	link(e, t) {
		this.nav.append(c(e, () => this.open(t)));
	}
}, k = class extends O {
	home() {
		return this.cameras(this.config.chamber_code);
	}
}, A = class extends O {
	home() {
		return this.receive();
	}
	navigation() {
		this.link("Históricos", () => this.registrations()), this.link("Lotes", () => this.lotList()), this.link("Alertas", () => this.alerts());
	}
}, j = class extends O {
	home() {
		return this.lotList();
	}
}, M = class extends O {
	async home() {
		return this.rooms = await this.client.list("/chambers"), this.attention();
	}
	navigation() {
		this.link("Cámaras", () => this.cameras()), this.link("Lotes", () => this.lotList()), this.link("Incidencias", () => this.incidents()), this.link("Alertas", () => this.alerts());
	}
}, N = class extends HTMLElement {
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
		t.replaceChildren(s("style", i));
		let n = s("label", void 0, "field");
		n.append(s("span", "Conexión de Consignas"));
		let r = s("select");
		r.append(y("Seleccionar…", "")), this.entries.forEach((e) => r.append(y(e.title, e.entry_id))), r.value = this.config.entry_id || "", r.addEventListener("change", () => {
			this.change("entry_id", r.value), this.render();
		}), n.append(r), t.append(n);
		let a = (e, n) => {
			let r = s("label", void 0, "field");
			r.append(s("span", n));
			let i = s("input");
			return i.value = String(this.config[e] || ""), i.addEventListener("change", () => this.change(e, i.value)), r.append(i), t.append(r), i;
		};
		if (this.config.type.endsWith("camera-card")) {
			let n = a("chamber_code", "Cámara"), r = s("datalist");
			r.id = "chambers", n.setAttribute("list", r.id), t.append(r), this.state && this.config.entry_id && new e(this.state, this.config.entry_id).list("/chambers").then((e) => {
				for (let t of e) r.append(y(t.name, t.code));
			}).catch(() => {
				n.placeholder = "Configura primero la clave de operador";
			});
		} else a("title", "Título");
		t.append(s("p", "La URL y la clave de operador se configuran en la integración. Las tarjetas vienen incluidas con Consignas.", "muted"));
	}
};
customElements.define("consignas-card-editor", N), customElements.define("consignas-camera-card", k), customElements.define("consignas-lot-card", A), customElements.define("consignas-movement-card", j), customElements.define("consignas-app-card", M);
var P = window;
P.customCards ||= [];
for (let [e, t, n] of o) P.customCards.push({
	type: e,
	name: t,
	description: n,
	preview: !0
});
