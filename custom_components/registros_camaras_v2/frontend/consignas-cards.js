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
var i = new Intl.NumberFormat("es-ES", { maximumFractionDigits: 2 }), a = "\n:host{display:block;color:var(--primary-text-color);font-family:var(--paper-font-body1_-_font-family,inherit)}\n*{box-sizing:border-box}ha-card{display:flex;flex-direction:column;max-height:var(--consignas-card-max-height,calc(100dvh - 140px));padding:18px;background:var(--ha-card-background,var(--card-background-color));border-radius:var(--ha-card-border-radius,12px)}\nh2{font-size:20px;margin:0 0 12px;font-weight:600}h3{font-size:16px;margin:18px 0 8px}p{line-height:1.5;margin:8px 0}small,.muted{color:var(--secondary-text-color);line-height:1.5}\n.toolbar,.actions,.nav{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}.nav{border-bottom:1px solid var(--divider-color);padding-bottom:12px}\nbutton,select,input,textarea{font:inherit;color:inherit}button{border:1px solid var(--divider-color);border-radius:8px;padding:10px 12px;min-height:44px;background:var(--secondary-background-color);cursor:pointer}button.primary{background:var(--primary-color);color:var(--text-primary-color,#fff);border-color:transparent}button:disabled{opacity:.5;cursor:default}button.link{border:0;background:none;color:var(--primary-color);padding:4px;text-align:left;overflow-wrap:anywhere;min-height:36px}\nbutton:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible,summary:focus-visible{outline:2px solid var(--primary-color);outline-offset:2px}\n.body{min-height:0;max-height:70vh;overflow:auto;overscroll-behavior:contain;padding:2px}.status{white-space:pre-wrap;overflow-wrap:anywhere}.error{color:var(--error-color,#b00020)}.success{color:var(--success-color,#168039)}\n.metrics{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;margin:14px 0}.metric{min-width:0;padding:12px;background:var(--secondary-background-color);border-radius:10px}.metric strong{display:block;font-size:26px;margin-top:6px;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}.metric small{display:block}\ndl{margin:8px 0}dl>div{padding:7px 0;border-bottom:1px solid var(--divider-color)}dt{font-weight:600;font-size:13px}dd{margin:4px 0;overflow-wrap:anywhere}ul,ol{padding-left:22px}li{margin:6px 0}table{border-collapse:collapse;min-width:100%;font-size:13px}th,td{text-align:left;padding:8px;border-bottom:1px solid var(--divider-color);vertical-align:top}.table{overflow:auto}summary{cursor:pointer;padding:8px 0}\n.technical{font-size:13px;color:var(--secondary-text-color);margin:8px 0}.numeric{white-space:nowrap;font-variant-numeric:tabular-nums}caption{text-align:left;color:var(--secondary-text-color);padding:8px 0}.table td{min-width:100px;max-width:320px;overflow-wrap:break-word}\nlabel.field{display:block;margin:12px 0}label.field>span{display:block;margin-bottom:5px;font-weight:600}input:not([type=checkbox]),textarea,select{width:100%;padding:10px;background:var(--card-background-color);border:1px solid var(--divider-color);border-radius:6px;min-height:44px}input[type=checkbox]{width:20px;height:20px;vertical-align:middle}textarea{resize:vertical;min-height:85px}fieldset{min-width:0;margin:12px 0;padding:12px;border:1px solid var(--divider-color);border-radius:8px}legend{font-weight:600}.row{padding:8px 0;border-bottom:1px solid var(--divider-color)}.sticky{position:sticky;bottom:0;background:var(--card-background-color);padding:10px 0;margin-bottom:0}.search{margin:8px 0}.badge{display:inline-block;border-radius:20px;padding:5px 10px;background:var(--secondary-background-color)}\n@media(max-width:500px){ha-card{padding:12px}.body{max-height:72vh}fieldset{padding:8px}.metric strong{font-size:22px}}\n", o = [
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
		"Consignas, ocupación, plan y medias de cinco minutos."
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
var d = () => new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Madrid" }).format(/* @__PURE__ */ new Date()), f = (e, t = d()) => (Date.parse(t) - Date.parse(e)) / 864e5, p = "<label>Título<input required name=\"title\" maxlength=\"255\"></label><label>Fecha<input type=\"date\" name=\"date\"></label><label>Descripción<textarea required name=\"description\" maxlength=\"10000\"></textarea></label>";
function m() {
	let e = crypto.getRandomValues(/* @__PURE__ */ new Uint8Array(16));
	e[6] = e[6] & 15 | 64, e[8] = e[8] & 63 | 128;
	let t = Array.from(e, (e) => e.toString(16).padStart(2, "0")).join("");
	return `${t.slice(0, 8)}-${t.slice(8, 12)}-${t.slice(12, 16)}-${t.slice(16, 20)}-${t.slice(20)}`;
}
var h = (e, t) => e.querySelector(`[name="${t}"]`).value.trim(), g = (e, t) => Number(h(e, t));
function _(e, t) {
	let n = c("option", e);
	return n.value = t, n;
}
function v(e, t, n) {
	e.append(_("Selecciona…", ""));
	for (let n of t) e.append(_(n.name, String(n.id)));
	n && (e.value = String(n));
}
function y(e) {
	return {
		temperature_min: h(e, "tmin"),
		temperature_max: h(e, "tmax"),
		humidity_min: h(e, "hmin"),
		humidity_max: h(e, "hmax")
	};
}
var b = "<div class=\"metrics\"><label>°C mín.<input required name=\"tmin\" type=\"number\" step=\"any\"></label><label>°C máx.<input required name=\"tmax\" type=\"number\" step=\"any\"></label><label>% mín.<input required name=\"hmin\" type=\"number\" step=\"any\"></label><label>% máx.<input required name=\"hmax\" type=\"number\" step=\"any\"></label></div>";
function x(e, t) {
	e.querySelector("[name=tmin]").value = t.temperature_min, e.querySelector("[name=tmax]").value = t.temperature_max, e.querySelector("[name=hmin]").value = t.humidity_min, e.querySelector("[name=hmax]").value = t.humidity_max;
}
var S = "<label class=\"field\">Motivo<input name=\"reason\" required maxlength=\"4096\"></label>", C = {
	manual: "Manual",
	automatic: "Automática",
	empty: "Vacía",
	unassigned: "Sin plan",
	open: "Abierta",
	following: "En seguimiento",
	closed: "Cerrada",
	active: "Activa",
	ended: "Finalizada",
	superseded: "Recalculada",
	recorded: "Registrada"
}, w = class extends HTMLElement {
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
	live = /* @__PURE__ */ new Map();
	nav = c("div", void 0, "nav");
	notice = c("div", "", "status");
	body = c("div", void 0, "body");
	constructor() {
		super();
		let e = c("div"), t = document.createElement("ha-card");
		this.notice.setAttribute("role", "status"), t.append(this.header, this.nav, this.notice, this.body), e.append(t), this.attachShadow({ mode: "open" }).append(c("style", a), e);
	}
	setConfig(e) {
		this.config = e, this.start();
	}
	set hass(e) {
		for (let [t, n] of this.live) e.states[t] !== this.ha?.states[t] && this.updateReading(n, e.states[t]);
		this.ha = e, this.client ? this.client.hass = e : this.start();
	}
	connectedCallback() {
		this.start();
	}
	disconnectedCallback() {
		clearInterval(this.timer), this.page++;
	}
	updateReading(e, t) {
		e.textContent = t?.state.trim() && Number.isFinite(Number(t.state)) ? `${i.format(Number(t.state))} ${t.attributes.unit_of_measurement || e.dataset.unit}` : "Sin lectura";
	}
	renderHeader(e) {
		this.header.replaceChildren(), this.live.clear(), this.config.title && this.header.append(c("h2", this.config.title));
		let t = c("div", void 0, "metrics");
		for (let [n, r, i] of [[
			this.config.temperature_entity,
			"Temperatura real",
			"°C"
		], [
			this.config.humidity_entity,
			"Humedad real",
			"%"
		]]) {
			if (!n) continue;
			let a = c("div", void 0, "metric"), o = c("strong");
			o.dataset.unit = i, this.live.set(n, o), this.updateReading(o, e.states[n]), a.append(c("small", r), o), t.append(a);
		}
		this.live.size && this.header.append(t);
	}
	start() {
		if (!this.isConnected || !this.config || !this.ha) return;
		if (this.renderHeader(this.ha), clearInterval(this.timer), this.page++, this.body.replaceChildren(), this.nav.replaceChildren(), this.notice.replaceChildren(), !this.config.entry_id) {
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
		this.notice.replaceChildren(c("p", "Sin confirmación. Reintenta el mismo envío antes de continuar."), l("Reintentar", () => void this.send(this.pending)));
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
			let s = e.path.match(/^\/chambers\/(\d+)\/manual-/);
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
		return this.rooms.filter((e) => e.kind === "chamber" && e.code !== "villarroya-01-01-102");
	}
	async receive() {
		this.rooms = await this.client.list("/chambers");
		let e = c("form");
		e.innerHTML = `<label class="field">Lote<input required name="code" maxlength="255"></label><label class="field">Piezas<input required name="quantity" inputmode="numeric" pattern="[0-9]+"></label><label class="field">Entrada en 102<input type="date" name="date" required></label><label class="field">Destino tras 15 días<select required name="destination"></select></label>${S}<button class="primary">Registrar lote</button>`;
		let t = e.querySelector("[name=date]");
		return t.value = t.max = d(), v(e.querySelector("select"), this.destinations), e.onsubmit = (n) => {
			n.preventDefault(), this.save("/lots", {
				code: h(e, "code"),
				quantity: h(e, "quantity"),
				occurred_on: t.value,
				destination_id: g(e, "destination"),
				reason: h(e, "reason")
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
		v(i.querySelector("select"), this.destinations, Number(r.destination_id));
		let a = c("div"), o = (e = {}) => {
			let t = c("fieldset");
			t.innerHTML = "<legend>Movimiento</legend><label>Origen<select name=\"input\"></select></label><label>Piezas<input name=\"quantity\"></label><label>Destino<select name=\"destination\"></select></label><label>Fecha<input type=\"date\" name=\"date\"></label><label><input type=\"checkbox\"> Posición confirmada tras un periodo desconocido</label>";
			let n = t.querySelector("select");
			n.append(_("Después de 102", "intake"));
			for (let e = 1; e <= a.children.length; e++) n.append(_(`Traslado ${e}`, `${e}:moved`), _(`Resto ${e}`, `${e}:remainder`));
			n.value = String(e.input ?? "intake"), v(t.querySelector("[name=destination]"), this.rooms, Number(e.destination_id)), t.querySelector("[name=quantity]").value = String(e.quantity ?? ""), t.querySelector("[name=date]").value = String(e.occurred_on ?? ""), t.querySelector("[type=checkbox]").checked = !!e.position_confirmation, a.append(t);
		};
		for (let e of r.movements || []) o(e);
		let s = this.gaps(r.gaps || []);
		i.append(a, l("Añadir movimiento", () => o()), l("Quitar último", () => a.lastElementChild?.remove()), s), i.insertAdjacentHTML("beforeend", `<p><label><input type="checkbox" name="confirmed"> Distribución actual comprobada</label></p>${S}<button class="primary">Guardar borrador</button>`);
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
					gaps: this.readGaps(s),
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
			from: h(e, "from"),
			to: h(e, "to")
		}));
	}
	async lotList() {
		await this.catalogue();
		let e = c("div");
		e.append(l("Recibir lote", () => this.open(() => this.receive())), l("Datos pendientes", () => this.open(() => this.registrations()))), this.lots.length || e.append(c("p", "Sin lotes"));
		for (let t of [...this.lots].reverse()) {
			let i = c("div", void 0, "row");
			i.append(l(t.code, () => this.open(() => this.lot(t.id)), "link"), c("p", `${n(t.initial_quantity)} piezas · ${r(t.created_on)} · ${f(t.created_on)} días`)), e.append(i);
		}
		return e;
	}
	async lot(e) {
		await this.catalogue();
		let t = `/lots/${e}`, [i, a] = await Promise.all([this.client.get(t), this.client.get(t + "/route")]), o = c("div"), { data: s, intake: p, history_knowledge: m } = i;
		o.append(c("h3", s.code), c("p", `${n(s.initial_quantity)} piezas · ${f(s.created_on)} días desde ${r(s.created_on)}`)), p && o.append(c("p", `102 · ${r(p.received_on)} → ${this.room(p.destination_id)} · ${r(p.due_on)}`));
		let _ = u("Corregir lote"), y = c("form");
		if (y.innerHTML = `<label>Código<input required name="code"></label>${S}<button>Corregir código</button>`, y.querySelector("input").value = s.code, y.onsubmit = (e) => {
			e.preventDefault(), this.save(t, {
				code: h(y, "code"),
				reason: h(y, "reason"),
				expected_revision: s.revision,
				expected_route_revision: i.route_revision
			}, "PATCH");
		}, _.append(y), p) {
			let e = c("form");
			e.innerHTML = `<label>Entrada en 102<input type="date" required name="date"></label><label>Destino<select required name="destination"></select></label>${S}<button>Corregir recepción</button>`, e.querySelector("input").value = p.received_on, v(e.querySelector("select"), this.destinations, p.destination_id), e.onsubmit = (n) => {
				n.preventDefault(), this.save(t + "/intake", {
					received_on: h(e, "date"),
					destination_id: g(e, "destination"),
					reason: h(e, "reason"),
					expected_revision: p.revision,
					expected_route_revision: i.route_revision
				}, "PATCH");
			}, _.append(e);
			let n = c("form"), r = this.gaps(m.gaps);
			n.append(r), n.insertAdjacentHTML("beforeend", `${S}<button>Guardar periodos desconocidos</button>`), n.onsubmit = (e) => {
				e.preventDefault(), this.save(t + "/history-knowledge", {
					expected_revision: m.revision,
					gaps: this.readGaps(r),
					reason: h(n, "reason")
				}, "PATCH");
			}, _.append(n);
		}
		o.append(_, c("h3", "Distribución actual"));
		let b = 0;
		do {
			let e = await this.client.get(t + "/portions", b ? { after: b } : {});
			for (let t of e.data) o.append(c("p", `${this.room(t.chamber_id)} · ${n(t.quantity)} piezas · ${r(t.occurred_on)}${t.finished ? "" : ` · ${f(t.occurred_on)} días`}`)), !t.finished && p?.status === "transferred" && o.append(this.move(t));
			b = e.next_after;
		} while (b);
		o.append(c("h3", "Recorrido"));
		for (let e of a.movements) {
			let t = u(`${r(e.occurred_on)} · ${e.status === "cancelled" ? "Anulado" : `${n(e.quantity)} → ${this.room(e.destination_id)}`}`);
			e.movement_id === p?.movement_id ? t.append(c("p", "Traslado de 102. Para cambiarlo, corrige la recepción.")) : t.append(this.correct(e, a.route_revision)), o.append(t);
		}
		let x = u("Anotar incidencia"), C = c("form");
		C.innerHTML = "<label>Hecho<textarea required name=\"description\" maxlength=\"10000\"></textarea></label><label>Fecha<input type=\"date\" required name=\"date\"></label><button>Registrar</button>";
		let w = C.querySelector("[name=date]");
		return w.value = w.max = d(), C.onsubmit = (t) => {
			t.preventDefault(), this.save("/incidents", {
				lot_id: e,
				title: Array.from(h(C, "description").split("\n")[0]).slice(0, 255).join(""),
				description: h(C, "description"),
				occurred_on: h(C, "date") || null
			});
		}, x.append(C), o.append(x, l("Incidencias del lote", () => this.open(() => this.incidents(e)))), o;
	}
	move(e) {
		let t = u("Trasladar"), r = c("form");
		r.innerHTML = `<label>Piezas<input required inputmode="numeric" pattern="[0-9]+" name="quantity"></label><label>Destino<select required name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><details><summary>Referencia</summary><label>Nuevo lote de referencia<select name="reference"></select></label></details>${S}<output class="field"></output><button class="primary">Trasladar</button>`, r.querySelector("input").value = e.quantity.split(".")[0];
		let i = r.querySelector("[name=date]");
		i.value = i.max = d(), i.min = e.occurred_on;
		let a = r.querySelector("[name=quantity]"), o = r.querySelector("output");
		return a.oninput = () => {
			let t = a.value.trim(), r = BigInt(e.quantity.split(".")[0]), i = /^\d+$/.test(t) ? BigInt(t) : 0n, s = i > 0n && i <= r;
			a.setCustomValidity(s ? "" : `Entre 1 y ${n(r)} piezas`), o.textContent = s ? `${n(i)} salen · ${n(r - i)} quedan` : "";
		}, a.dispatchEvent(new Event("input")), v(r.querySelector("select"), this.rooms.filter((t) => t.id !== e.chamber_id)), v(r.querySelector("[name=reference]"), this.lots.map((e) => ({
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
		let n = c("form");
		return n.innerHTML = `<label>Piezas<input name="quantity"></label><label>Destino<select name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><label><input type="checkbox"> Anular registro</label>${S}<button>Corregir movimiento</button>`, n.querySelector("input").value = e.quantity || "", v(n.querySelector("select"), this.rooms, e.destination_id), n.querySelector("[name=date]").value = e.occurred_on, n.querySelector("[name=date]").max = d(), n.onsubmit = (r) => {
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
		let n = c("div");
		for (let e of t) {
			let t = c("div", void 0, "row");
			t.append(l(e.name, () => this.open(() => this.cameras(e.code)), "link")), n.append(t);
		}
		return n;
	}
	async camera(e) {
		let t = c("div"), i = `/chambers/${e.id}`, [a, o] = await Promise.all([this.client.get(i + "/setpoint"), this.client.get(i + "/sensors", {
			at: (/* @__PURE__ */ new Date()).toISOString(),
			limit: 100
		})]), s = a.state;
		t.append(c("h3", `${e.name} · ${C[s.mode] || s.mode}`));
		let u = c("div", void 0, "metrics");
		t.append(u);
		let d = await Promise.all(o.data.map((e) => this.client.get(`/sensors/${e.id}/reading-windows`)));
		for (let [e, t] of o.data.entries()) {
			let { data: n, to: r } = d[e], i = n.at(-1), a = i && Date.parse(r) - Date.parse(i.ends_at) >= 3e5, o = c("div", void 0, "metric");
			o.append(c("small", `${t.name} · Media de 5 min`), c("strong", this.reading(a ? void 0 : i)), c("small", i ? `${a ? "Último intervalo: " : ""}${this.time(i.starts_at)}` : "Últimas 24 h"), l("Historial", () => this.open(() => this.climate(t)), "link")), u.append(o);
		}
		o.data.length || t.append(c("p", "Sin sensores asignados.")), s.applied && t.append(c("p", `Consigna: ${n(s.applied.temperature_min)}–${n(s.applied.temperature_max)} °C · ${n(s.applied.humidity_min)}–${n(s.applied.humidity_max)} %`)), s.next_stage_on && t.append(c("p", `Siguiente etapa: ${r(s.next_stage_on)}`));
		let f = s.participants.reduce((e, t) => e + BigInt(t.quantity.split(".")[0]), 0n);
		t.append(c("h3", `${n(f)} piezas · ${s.participants.length} lotes`));
		for (let e of s.participants) {
			let r = this.lots.find((t) => t.id === e.lot_id);
			t.append(l(`${r?.code || e.lot_id} · ${n(e.quantity)} piezas${e.lot_id === s.reference_lot_id ? " · Referencia" : ""}`, () => this.open(() => this.lot(e.lot_id)), "link"), c("br"));
		}
		return e.kind === "chamber" && t.append(l("Plan de la cámara", () => this.open(() => this.plan(e)))), s.applied && t.append(l("Ajustar consigna", () => this.open(async () => {
			let e = c("form");
			return e.innerHTML = `<h3>Consigna manual</h3>${b}${S}<button class="primary">Aplicar</button>`, x(e, s.applied), e.onsubmit = (t) => {
				t.preventDefault(), this.save(i + "/manual-setpoints", {
					limits: y(e),
					reason: h(e, "reason"),
					expected_revision: a.revision
				});
			}, s.active_manual_id && e.append(l("Retirar ajuste", () => {
				e.reportValidity() && this.save(i + "/manual-setpoint-withdrawals", {
					manual_id: s.active_manual_id,
					reason: h(e, "reason"),
					expected_revision: a.revision
				});
			})), e;
		}))), t;
	}
	time(e) {
		return new Date(e).toLocaleString("es-ES", {
			timeZone: "Europe/Madrid",
			dateStyle: "short",
			timeStyle: "short"
		});
	}
	reading(e) {
		return e && e.mean !== null && !e.invalid_count ? `${i.format(Number(e.mean))} ${e.unit}` : "Sin lectura";
	}
	async climate(e, t = d()) {
		let n = c("div");
		n.append(c("h3", `${e.name} · medias de 5 min`));
		let r = c("input");
		r.type = "date", r.max = d(), r.value = t, r.onchange = () => {
			r.value && r.checkValidity() && this.open(() => this.climate(e, r.value));
		}, n.append(r);
		let i = (e) => {
			let t = Date.parse(e);
			return t - Number(new Intl.DateTimeFormat("es-ES", {
				timeZone: "Europe/Madrid",
				hour: "2-digit",
				hourCycle: "h23"
			}).format(t)) * 36e5;
		}, a = i(t), o = Math.min(Date.now() - 1e3, i(new Date(Date.parse(t) + 864e5).toISOString().slice(0, 10)));
		if (o < a + 3e5) return n.append(c("p", "Todavía no hay intervalos completos.")), n;
		let { data: s } = await this.client.get(`/sensors/${e.id}/reading-windows`, {
			from: new Date(a).toISOString(),
			to: new Date(o).toISOString()
		}), l = new Map(s.map((e) => [Date.parse(e.starts_at), e])), u = c("table");
		u.innerHTML = "<thead><tr><th>Inicio · Madrid</th><th>Media</th></tr></thead>";
		let f = u.createTBody();
		for (let e = a; e + 3e5 <= o; e += 3e5) {
			let t = f.insertRow();
			t.insertCell().textContent = this.time(new Date(e).toISOString()), t.insertCell().textContent = this.reading(l.get(e));
		}
		return n.append(u), n;
	}
	async plan(e) {
		let t = `/chambers/${e.id}/plan`, { plan: n, current_version: r } = await this.client.get(t), i = c("form");
		i.innerHTML = "<label>Título<input name=\"title\" required></label><p>Duración en días. Deja vacía solo la última etapa.</p>", i.querySelector("input").value = r?.title || e.name;
		let a = c("div"), o = (e) => {
			let t = c("fieldset");
			t.innerHTML = `<label>Etapa<input required name="name"></label><label>Días<input type="number" min="1" name="days"></label>${b}`, e && (t.querySelector("input").value = e.name, t.querySelector("[name=days]").value = String(e.duration_days || ""), x(t, e));
			let n = u("Desviaciones sostenidas"), r = (e) => {
				let t = c("fieldset");
				t.innerHTML = "<select aria-label=\"Magnitud\" name=\"metric\"><option value=\"temperature\">Temperatura</option><option value=\"humidity\">Humedad</option></select><select name=\"mode\" aria-label=\"Modo\"><option value=\"continuous\">Continua</option><option value=\"cumulative\">Acumulada</option></select><label>Tolerancia inferior<input name=\"permitted_below\" required></label><label>Tolerancia superior<input name=\"permitted_above\" required></label><label>Horas<input name=\"duration_hours\" required></label><label>Ventana en horas (acumulada)<input name=\"window_hours\"></label>";
				for (let n of t.querySelectorAll("[name]")) n.value = String(e[n.name] ?? "");
				t.append(l("Quitar regla", () => t.remove())), n.append(t);
			}, i = (e) => ({
				metric: e,
				mode: "continuous",
				permitted_below: "0",
				permitted_above: "0",
				duration_hours: "8"
			});
			for (let t of e?.rules || [i("temperature"), i("humidity")]) r(t);
			n.append(l("Añadir regla", () => r(i("temperature")))), t.append(n, l("Quitar etapa", () => t.remove())), a.append(t);
		};
		r ? r.steps.forEach(o) : o(), i.append(a, l("Añadir etapa", () => o())), i.insertAdjacentHTML("beforeend", `${S}<button class="primary">Publicar versión</button>`), i.onsubmit = (e) => {
			e.preventDefault();
			let o = Array.from(a.children, (e) => ({
				name: h(e, "name"),
				duration_days: g(e, "days") || null,
				...y(e),
				rules: Array.from(e.querySelectorAll("details fieldset"), (e) => ({
					metric: h(e, "metric"),
					mode: h(e, "mode"),
					permitted_below: h(e, "permitted_below"),
					permitted_above: h(e, "permitted_above"),
					duration_hours: h(e, "duration_hours"),
					window_hours: h(e, "window_hours") || null
				}))
			}));
			this.save(n ? `/plans/${n.id}/versions` : t, {
				title: h(i, "title"),
				steps: o,
				reason: h(i, "reason"),
				...n ? { expected_revision: r.revision } : {}
			});
		};
		let s = c("div");
		if (s.append(c("h3", `${e.name} · ${r ? `Versión ${r.revision}` : "Nuevo plan"}`)), !n) {
			let e = await this.client.list("/plans");
			if (e.length) {
				let n = c("form");
				n.innerHTML = `<label>Copiar plan<select required name="source"></select></label>${S}<button>Copiar y aplicar</button>`, v(n.querySelector("select"), e), n.onsubmit = (e) => {
					e.preventDefault(), this.save(t, {
						source_plan_id: g(n, "source"),
						reason: h(n, "reason")
					});
				}, s.append(n);
			}
		}
		return s.append(i), s;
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
			e.fact_status === "recorded" ? "" : C[e.fact_status] || e.fact_status,
			C[e.status] || e.status,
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
		if (n.append(c("h3", a.title), c("p", a.description), c("p", C[a.fact_status] || a.fact_status)), a.lots?.length && n.append(c("p", `Lotes: ${a.lots.map((e) => e.code).join(", ")}`)), a.new_evidence_since_closure && n.append(c("strong", "Nuevos datos tras el cierre")), a.deviation) {
			let e = a.deviation;
			n.append(c("p", `Inicio: ${this.time(e.starts_at)} · Umbral alcanzado: ${this.time(e.threshold_at)}`), c("p", `${e.active ? "Evaluada hasta" : "Fin"}: ${this.time(e.ends_at)}`));
		} else a.occurred_on && n.append(c("p", r(a.occurred_on)));
		if (a.origin === "manual") {
			let e = u("Corregir anotación"), t = c("form");
			t.innerHTML = `${p}<button>Guardar corrección</button>`, t.querySelector("[name=title]").value = a.title, t.querySelector("[name=date]").value = a.occurred_on ?? "", t.querySelector("textarea").value = a.description, t.onsubmit = (e) => {
				e.preventDefault(), this.save(i, {
					title: h(t, "title"),
					description: h(t, "description"),
					occurred_on: h(t, "date") || null,
					expected_revision: a.revision
				}, "PATCH");
			}, e.append(t), n.append(e);
		}
		let s = c("form");
		s.innerHTML = "<label>Estado<select name=\"status\"><option value=\"open\">Abierta</option><option value=\"following\">En seguimiento</option><option value=\"closed\">Cerrada</option></select></label><button>Guardar estado</button>", s.querySelector("select").value = a.status, s.onsubmit = (e) => {
			e.preventDefault(), this.save(i + "/management", {
				status: h(s, "status"),
				expected_revision: a.revision
			}, "PATCH");
		}, n.append(s, c("h3", "Actuaciones"));
		for (let e of o.data) {
			let t = u(String(e.description)), r = c("form");
			r.innerHTML = "<label>Descripción<textarea required name=\"description\"></textarea></label><button>Corregir actuación</button>", r.querySelector("textarea").value = String(e.description), r.onsubmit = (t) => {
				t.preventDefault(), this.save(`${i}/actions/${e.action_id}`, {
					description: h(r, "description"),
					expected_revision: e.revision
				}, "PATCH");
			}, t.append(r), n.append(t);
		}
		let d = o.next_before;
		d && n.append(l("Actuaciones anteriores", () => this.open(() => this.incident(e, d))));
		let f = c("form");
		return f.innerHTML = "<label>Nueva actuación<textarea name=\"description\" required></textarea></label><button class=\"primary\">Anotar</button>", f.onsubmit = (e) => {
			e.preventDefault(), this.save(i + "/actions", { description: h(f, "description") });
		}, n.append(f), n;
	}
	link(e, t) {
		this.nav.append(l(e, () => this.open(t)));
	}
}, T = class extends w {
	home() {
		return this.cameras(this.config.chamber_code);
	}
}, E = class extends w {
	home() {
		return this.receive();
	}
	navigation() {
		this.link("Históricos", () => this.registrations()), this.link("Lotes", () => this.lotList());
	}
}, D = class extends w {
	home() {
		return this.lotList();
	}
}, O = class extends w {
	async home() {
		return this.rooms = await this.client.list("/chambers"), this.attention();
	}
	navigation() {
		this.link("Cámaras", () => this.cameras()), this.link("Lotes", () => this.lotList()), this.link("Incidencias", () => this.incidents());
	}
}, k = class extends HTMLElement {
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
		t.replaceChildren(c("style", a));
		let n = c("label", void 0, "field");
		n.append(c("span", "Conexión de Consignas"));
		let r = c("select");
		r.append(_("Seleccionar…", "")), this.entries.forEach((e) => r.append(_(e.title, e.entry_id))), r.value = this.config.entry_id || "", r.addEventListener("change", () => {
			this.change("entry_id", r.value), this.render();
		}), n.append(r), t.append(n);
		let i = (e, n) => {
			let r = c("label", void 0, "field");
			r.append(c("span", n));
			let i = c("input");
			return i.value = String(this.config[e] || ""), i.addEventListener("change", () => this.change(e, i.value)), r.append(i), t.append(r), i;
		};
		if (i("title", "Título"), this.config.type.endsWith("camera-card")) {
			let n = i("chamber_code", "Cámara");
			i("temperature_entity", "Entidad de temperatura"), i("humidity_entity", "Entidad de humedad");
			let r = c("datalist");
			r.id = "chambers", n.setAttribute("list", r.id), t.append(r), this.state && this.config.entry_id && new e(this.state, this.config.entry_id).list("/chambers").then((e) => {
				for (let t of e) r.append(_(t.name, t.code));
			}).catch(() => {
				n.placeholder = "Configura primero la clave de operador";
			});
		}
		t.append(c("p", "La URL y la clave de operador se configuran en la integración. Las tarjetas vienen incluidas con Consignas.", "muted"));
	}
};
customElements.define("consignas-card-editor", k), customElements.define("consignas-camera-card", T), customElements.define("consignas-lot-card", E), customElements.define("consignas-movement-card", D), customElements.define("consignas-app-card", O);
var A = window;
A.customCards ||= [];
for (let [e, t, n] of s) A.customCards.push({
	type: e,
	name: t,
	description: n,
	preview: !0
});
