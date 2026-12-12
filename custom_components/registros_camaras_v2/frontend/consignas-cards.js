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
		let r = await this.request("GET", e, void 0, n);
		if (!r.ok) throw Error(t(r));
		return r.result;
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
var u = () => new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Madrid" }).format(/* @__PURE__ */ new Date()), d = (e, t = u()) => (Date.parse(t) - Date.parse(e)) / 864e5, f = (e, t) => e.querySelector(`[name="${t}"]`).value.trim(), p = (e, t) => Number(f(e, t));
function m(e, t) {
	let n = s("option", e);
	return n.value = t, n;
}
function h(e, t, n) {
	e.append(m("Selecciona…", ""));
	for (let n of t) e.append(m(n.name, String(n.id)));
	n && (e.value = String(n));
}
function g(e) {
	return {
		temperature_min: f(e, "tmin"),
		temperature_max: f(e, "tmax"),
		humidity_min: f(e, "hmin"),
		humidity_max: f(e, "hmax")
	};
}
var _ = "<div class=\"metrics\"><label>°C mín.<input required name=\"tmin\" type=\"number\" step=\"any\"></label><label>°C máx.<input required name=\"tmax\" type=\"number\" step=\"any\"></label><label>% mín.<input required name=\"hmin\" type=\"number\" step=\"any\"></label><label>% máx.<input required name=\"hmax\" type=\"number\" step=\"any\"></label></div>";
function v(e, t) {
	e.querySelector("[name=tmin]").value = t.temperature_min, e.querySelector("[name=tmax]").value = t.temperature_max, e.querySelector("[name=hmin]").value = t.humidity_min, e.querySelector("[name=hmax]").value = t.humidity_max;
}
var y = "<label class=\"field\">Motivo<input name=\"reason\" required maxlength=\"4096\"></label>", b = {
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
}, x = class extends HTMLElement {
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
	nav = s("div", void 0, "nav");
	notice = s("div", "", "status");
	heading = s("h2");
	body = s("div", void 0, "body");
	constructor() {
		super();
		let e = s("div"), t = document.createElement("ha-card");
		this.notice.setAttribute("role", "status"), t.append(this.heading, this.nav, this.notice, this.body), e.append(t), this.attachShadow({ mode: "open" }).append(s("style", a), e);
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
		if (clearInterval(this.timer), this.page++, this.heading.textContent = this.config.title || o.find(([e]) => this.localName === e)?.[1] || "Consignas", this.body.replaceChildren(), this.nav.replaceChildren(), this.notice.replaceChildren(), !this.config.entry_id) {
			this.notice.textContent = "Selecciona la conexión de Consignas en el editor.";
			return;
		}
		this.client = new e(this.ha, this.config.entry_id), this.nav.append(c("Inicio", () => this.open(() => this.home())), c("Actualizar", () => this.open(this.current))), this.navigation();
		let t = sessionStorage.getItem(this.key);
		this.pending = t ? JSON.parse(t) : void 0, this.pending ? this.retry() : this.open(() => this.home()), this.timer = setInterval(() => {
			this.busy || this.pending || this.body.querySelector("form,details[open]") || this.open(this.current);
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
			n === this.page && (this.notice.textContent = String(e));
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
				command_id: crypto.randomUUID()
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
				}), "primary"), c("Volver", () => this.notice.replaceChildren()));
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
	async list(e) {
		let t = [], n = 1;
		for (;;) {
			let r = await this.client.get(e, {
				per_page: 100,
				page: n
			});
			if (t.push(...r.data), !r.next_page_url) return t;
			n++;
		}
	}
	async catalogue() {
		[this.rooms, this.lots] = await Promise.all([this.list("/chambers"), this.list("/lots")]);
	}
	room(e) {
		return this.rooms.find((t) => t.id === e)?.name || `#${e}`;
	}
	get destinations() {
		return this.rooms.filter((e) => e.kind === "chamber" && e.code !== "villarroya-01-01-102");
	}
	async receive() {
		this.rooms = await this.list("/chambers");
		let e = s("form");
		e.innerHTML = `<h3>Recepción en 102 · 15 días</h3><label class="field">Lote<input required name="code" maxlength="255"></label><label class="field">Piezas<input required name="quantity" inputmode="numeric" pattern="[0-9]+"></label><label class="field">Entrada<input type="date" name="date" required></label><label class="field">Cámara de destino<select required name="destination"></select></label>${y}<button class="primary">Registrar lote</button>`;
		let t = e.querySelector("[name=date]");
		return t.value = t.max = u(), h(e.querySelector("select"), this.destinations), e.onsubmit = (n) => {
			n.preventDefault(), this.save("/lots", {
				code: f(e, "code"),
				quantity: f(e, "quantity"),
				occurred_on: t.value,
				destination_id: p(e, "destination"),
				reason: f(e, "reason")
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
		this.rooms = await this.list("/chambers");
		let t = e ? `/lot-registrations/${e}` : "/lot-registrations", n = e ? await this.client.get(t) : void 0, r = n?.content || {}, i = s("form");
		i.innerHTML = "<h3>Registro histórico</h3><label>Lote<input name=\"code\"></label><label>Piezas<input name=\"quantity\" inputmode=\"numeric\"></label><label>Entrada en 102<input type=\"date\" name=\"received_on\"></label><label>Destino tras 15 días<select name=\"destination\"></select></label><label>Información pendiente<textarea name=\"pending\"></textarea></label>";
		for (let e of [
			"code",
			"quantity",
			"received_on",
			"pending"
		]) i.querySelector(`[name=${e}]`).value = String(r[e] ?? "");
		h(i.querySelector("select"), this.destinations, Number(r.destination_id));
		let a = s("div"), o = (e = {}) => {
			let t = s("fieldset");
			t.innerHTML = "<legend>Movimiento</legend><label>Origen<select name=\"input\"></select></label><label>Piezas<input name=\"quantity\"></label><label>Destino<select name=\"destination\"></select></label><label>Fecha<input type=\"date\" name=\"date\"></label><label><input type=\"checkbox\"> Posición confirmada tras un periodo desconocido</label>";
			let n = t.querySelector("select");
			n.append(m("Después de 102", "intake"));
			for (let e = 1; e <= a.children.length; e++) n.append(m(`Traslado ${e}`, `${e}:moved`), m(`Resto ${e}`, `${e}:remainder`));
			n.value = String(e.input ?? "intake"), h(t.querySelector("[name=destination]"), this.rooms, Number(e.destination_id)), t.querySelector("[name=quantity]").value = String(e.quantity ?? ""), t.querySelector("[name=date]").value = String(e.occurred_on ?? ""), t.querySelector("[type=checkbox]").checked = !!e.position_confirmation, a.append(t);
		};
		for (let e of r.movements || []) o(e);
		let l = this.gaps(r.gaps || []);
		i.append(a, c("Añadir movimiento", () => o()), c("Quitar último", () => a.lastElementChild?.remove()), l), i.insertAdjacentHTML("beforeend", `<p><label><input type="checkbox" name="confirmed"> Distribución actual comprobada</label></p>${y}<button class="primary">Guardar borrador</button>`);
		let u = i.querySelector("[name=confirmed]");
		u.checked = !!r.current_confirmed, i.onsubmit = (r) => {
			r.preventDefault(), this.save(t, {
				expected_revision: n?.revision || 0,
				reason: f(i, "reason"),
				document: {
					code: f(i, "code") || null,
					quantity: f(i, "quantity") || null,
					received_on: f(i, "received_on") || null,
					destination_id: p(i, "destination") || null,
					pending: f(i, "pending") || null,
					current_confirmed: u.checked,
					gaps: this.readGaps(l),
					movements: Array.from(a.children, (e) => ({
						input: f(e, "input"),
						destination_id: p(e, "destination") || null,
						quantity: f(e, "quantity") || null,
						occurred_on: f(e, "date") || null,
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
			from: f(e, "from"),
			to: f(e, "to")
		}));
	}
	async lotList() {
		await this.catalogue();
		let e = s("div");
		e.append(s("h3", `${this.lots.length} lotes`));
		for (let t of [...this.lots].reverse()) {
			let i = s("div", void 0, "row");
			i.append(c(t.code, () => this.open(() => this.lot(t.id)), "link"), s("p", `${n(t.initial_quantity)} piezas · ${r(t.created_on)} · ${d(t.created_on)} días`)), e.append(i);
		}
		return e;
	}
	async lot(e) {
		let t = `/lots/${e}`, [i, a] = await Promise.all([this.client.get(t), this.client.get(t + "/route")]), o = s("div"), { data: u, intake: m, history_knowledge: g } = i;
		o.append(s("h3", u.code), s("p", `${n(u.initial_quantity)} piezas · ${d(u.created_on)} días desde ${r(u.created_on)}`)), m && o.append(s("p", `102 · ${r(m.received_on)} → ${this.room(m.destination_id)} · ${r(m.due_on)}`));
		let _ = l("Corregir lote"), v = s("form");
		if (v.innerHTML = `<label>Código<input required name="code"></label>${y}<button>Corregir código</button>`, v.querySelector("input").value = u.code, v.onsubmit = (e) => {
			e.preventDefault(), this.save(t, {
				code: f(v, "code"),
				reason: f(v, "reason"),
				expected_revision: u.revision,
				expected_route_revision: i.route_revision
			}, "PATCH");
		}, _.append(v), m) {
			let e = s("form");
			e.innerHTML = `<label>Entrada en 102<input type="date" required name="date"></label><label>Destino<select required name="destination"></select></label>${y}<button>Corregir recepción</button>`, e.querySelector("input").value = m.received_on, h(e.querySelector("select"), this.destinations, m.destination_id), e.onsubmit = (n) => {
				n.preventDefault(), this.save(t + "/intake", {
					received_on: f(e, "date"),
					destination_id: p(e, "destination"),
					reason: f(e, "reason"),
					expected_revision: m.revision,
					expected_route_revision: i.route_revision
				}, "PATCH");
			}, _.append(e);
			let n = s("form"), r = this.gaps(g.gaps);
			n.append(r), n.insertAdjacentHTML("beforeend", `${y}<button>Guardar periodos desconocidos</button>`), n.onsubmit = (e) => {
				e.preventDefault(), this.save(t + "/history-knowledge", {
					expected_revision: g.revision,
					gaps: this.readGaps(r),
					reason: f(n, "reason")
				}, "PATCH");
			}, _.append(n);
		}
		o.append(_, s("h3", "Distribución actual"));
		let b = 0;
		do {
			let e = await this.client.get(t + "/portions", b ? { after: b } : {});
			for (let t of e.data) o.append(s("p", `${this.room(t.chamber_id)} · ${n(t.quantity)} piezas · ${r(t.occurred_on)}${t.finished ? "" : ` · ${d(t.occurred_on)} días`}`)), !t.finished && m?.status === "transferred" && o.append(this.move(t));
			b = e.next_after;
		} while (b);
		o.append(s("h3", "Recorrido"));
		for (let e of a.movements) {
			let t = l(`${r(e.occurred_on)} · ${e.status === "cancelled" ? "Anulado" : `${n(e.quantity)} → ${this.room(e.destination_id)}`}`);
			e.movement_id === m?.movement_id ? t.append(s("p", "Traslado de 102. Para cambiarlo, corrige la recepción.")) : t.append(this.correct(e, a.route_revision)), o.append(t);
		}
		let x = l("Anotar incidencia"), S = s("form");
		return S.innerHTML = "<label>Título<input required name=\"title\"></label><label>Fecha<input type=\"date\" name=\"date\"></label><label>Descripción<textarea required name=\"description\"></textarea></label><button>Registrar</button>", S.onsubmit = (t) => {
			t.preventDefault(), this.save("/incidents", {
				lot_id: e,
				title: f(S, "title"),
				description: f(S, "description"),
				occurred_on: f(S, "date") || null
			});
		}, x.append(S), o.append(x, c("Incidencias del lote", () => this.open(() => this.incidents(e)))), o;
	}
	move(e) {
		let t = l("Mover todo o una parte"), n = s("form");
		return n.innerHTML = `<label>Piezas<input required inputmode="numeric" pattern="[0-9]+" name="quantity"></label><label>Destino<select required name="destination"></select></label><label>Fecha<input type="date" required name="date"></label><label>Nueva referencia si hay empate<select name="reference"></select></label>${y}<button class="primary">Trasladar</button>`, n.querySelector("input").value = e.quantity.split(".")[0], n.querySelector("[name=date]").value = u(), h(n.querySelector("select"), this.rooms.filter((t) => t.id !== e.chamber_id)), h(n.querySelector("[name=reference]"), this.lots.map((e) => ({
			id: e.id,
			name: e.code
		}))), n.onsubmit = (t) => {
			t.preventDefault(), this.save(`/lot-portions/${e.id}/movements`, {
				quantity: f(n, "quantity"),
				destination_id: p(n, "destination"),
				occurred_on: f(n, "date"),
				reason: f(n, "reason"),
				next_reference_lot_id: p(n, "reference") || null
			});
		}, t.append(n), t;
	}
	correct(e, t) {
		let n = s("form");
		return n.innerHTML = `<label>Piezas<input name="quantity"></label><label>Destino<select name="destination"></select></label><label>Fecha<input type="date" required name="date"></label><label><input type="checkbox"> Anular movimiento</label>${y}<button>Corregir movimiento</button>`, n.querySelector("input").value = e.quantity || "", h(n.querySelector("select"), this.rooms, e.destination_id), n.querySelector("[name=date]").value = e.occurred_on, n.onsubmit = (r) => {
			r.preventDefault();
			let i = n.querySelector("[type=checkbox]").checked;
			this.save(`/movements/${e.movement_id}`, {
				expected_revision: e.revision,
				expected_route_revision: t,
				occurred_on: f(n, "date"),
				reason: f(n, "reason"),
				...i ? { status: "cancelled" } : {
					status: "corrected",
					quantity: f(n, "quantity"),
					destination_id: p(n, "destination")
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
	async camera(e) {
		let t = s("div"), i = `/chambers/${e.id}`, [a, o] = await Promise.all([this.client.get(i + "/setpoint"), this.client.get(i + "/sensors", {
			at: (/* @__PURE__ */ new Date()).toISOString(),
			limit: 100
		})]), l = a.state;
		t.append(s("h3", `${e.name} · ${b[l.mode] || l.mode}`));
		let u = s("div", void 0, "metrics");
		t.append(u);
		let d = await Promise.all(o.data.map((e) => this.client.get(`/sensors/${e.id}/reading-windows`)));
		for (let [e, t] of o.data.entries()) {
			let { data: n, to: r } = d[e], i = n.at(-1), a = i && Date.parse(r) - Date.parse(i.ends_at) >= 3e5, o = s("div", void 0, "metric");
			o.append(s("small", t.name), s("strong", this.reading(a ? void 0 : i)), s("small", i ? `${a ? "Último intervalo: " : ""}${this.time(i.starts_at)}` : "Últimas 24 h"), c("Historial", () => this.open(() => this.climate(t)), "link")), u.append(o);
		}
		o.data.length || t.append(s("p", "Sin sensores asignados.")), l.applied && t.append(s("p", `Consigna: ${n(l.applied.temperature_min)}–${n(l.applied.temperature_max)} °C · ${n(l.applied.humidity_min)}–${n(l.applied.humidity_max)} %`)), l.next_stage_on && t.append(s("p", `Siguiente etapa: ${r(l.next_stage_on)}`));
		let p = l.participants.reduce((e, t) => e + BigInt(t.quantity.split(".")[0]), 0n);
		t.append(s("h3", `${n(p)} piezas · ${l.participants.length} lotes`));
		for (let e of l.participants) {
			let r = this.lots.find((t) => t.id === e.lot_id);
			t.append(c(`${r?.code || e.lot_id} · ${n(e.quantity)} piezas${e.lot_id === l.reference_lot_id ? " · Referencia" : ""}`, () => this.open(() => this.lot(e.lot_id)), "link"), s("br"));
		}
		return e.kind === "chamber" && t.append(c("Plan de la cámara", () => this.open(() => this.plan(e)))), l.applied && t.append(c("Ajustar consigna", () => this.open(async () => {
			let e = s("form");
			return e.innerHTML = `<h3>Consigna manual</h3>${_}${y}<button class="primary">Aplicar</button>`, v(e, l.applied), e.onsubmit = (t) => {
				t.preventDefault(), this.save(i + "/manual-setpoints", {
					limits: g(e),
					reason: f(e, "reason"),
					expected_revision: a.revision
				});
			}, l.active_manual_id && e.append(c("Retirar ajuste", () => {
				e.reportValidity() && this.save(i + "/manual-setpoint-withdrawals", {
					manual_id: l.active_manual_id,
					reason: f(e, "reason"),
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
	async climate(e, t = u()) {
		let n = s("div");
		n.append(s("h3", `${e.name} · medias de 5 min`));
		let r = s("input");
		r.type = "date", r.max = u(), r.value = t, r.onchange = () => {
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
		if (o < a + 3e5) return n.append(s("p", "Todavía no hay intervalos completos.")), n;
		let { data: c } = await this.client.get(`/sensors/${e.id}/reading-windows`, {
			from: new Date(a).toISOString(),
			to: new Date(o).toISOString()
		}), l = new Map(c.map((e) => [Date.parse(e.starts_at), e])), d = s("table");
		d.innerHTML = "<thead><tr><th>Inicio · Madrid</th><th>Media</th></tr></thead>";
		let f = d.createTBody();
		for (let e = a; e + 3e5 <= o; e += 3e5) {
			let t = f.insertRow();
			t.insertCell().textContent = this.time(new Date(e).toISOString()), t.insertCell().textContent = this.reading(l.get(e));
		}
		return n.append(d), n;
	}
	async plan(e) {
		let t = `/chambers/${e.id}/plan`, { plan: n, current_version: r } = await this.client.get(t), i = s("form");
		i.innerHTML = "<label>Título<input name=\"title\" required></label><p>Duración en días. Deja vacía solo la última etapa.</p>", i.querySelector("input").value = r?.title || e.name;
		let a = s("div"), o = (e) => {
			let t = s("fieldset");
			t.innerHTML = `<label>Etapa<input required name="name"></label><label>Días<input type="number" min="1" name="days"></label>${_}`, e && (t.querySelector("input").value = e.name, t.querySelector("[name=days]").value = String(e.duration_days || ""), v(t, e));
			let n = l("Desviaciones sostenidas"), r = (e) => {
				let t = s("fieldset");
				t.innerHTML = "<select aria-label=\"Magnitud\" name=\"metric\"><option value=\"temperature\">Temperatura</option><option value=\"humidity\">Humedad</option></select><select name=\"mode\" aria-label=\"Modo\"><option value=\"continuous\">Continua</option><option value=\"cumulative\">Acumulada</option></select><label>Tolerancia inferior<input name=\"permitted_below\" required></label><label>Tolerancia superior<input name=\"permitted_above\" required></label><label>Horas<input name=\"duration_hours\" required></label><label>Ventana en horas (acumulada)<input name=\"window_hours\"></label>";
				for (let n of t.querySelectorAll("[name]")) n.value = String(e[n.name] ?? "");
				t.append(c("Quitar regla", () => t.remove())), n.append(t);
			}, i = (e) => ({
				metric: e,
				mode: "continuous",
				permitted_below: "0",
				permitted_above: "0",
				duration_hours: "8"
			});
			for (let t of e?.rules || [i("temperature"), i("humidity")]) r(t);
			n.append(c("Añadir regla", () => r(i("temperature")))), t.append(n, c("Quitar etapa", () => t.remove())), a.append(t);
		};
		r ? r.steps.forEach(o) : o(), i.append(a, c("Añadir etapa", () => o())), i.insertAdjacentHTML("beforeend", `${y}<button class="primary">Publicar versión</button>`), i.onsubmit = (e) => {
			e.preventDefault();
			let o = Array.from(a.children, (e) => ({
				name: f(e, "name"),
				duration_days: p(e, "days") || null,
				...g(e),
				rules: Array.from(e.querySelectorAll("details fieldset"), (e) => ({
					metric: f(e, "metric"),
					mode: f(e, "mode"),
					permitted_below: f(e, "permitted_below"),
					permitted_above: f(e, "permitted_above"),
					duration_hours: f(e, "duration_hours"),
					window_hours: f(e, "window_hours") || null
				}))
			}));
			this.save(n ? `/plans/${n.id}/versions` : t, {
				title: f(i, "title"),
				steps: o,
				reason: f(i, "reason"),
				...n ? { expected_revision: r.revision } : {}
			});
		};
		let u = s("div");
		if (u.append(s("h3", `${e.name} · ${r ? `Versión ${r.revision}` : "Nuevo plan"}`)), !n) {
			let e = await this.list("/plans");
			if (e.length) {
				let n = s("form");
				n.innerHTML = `<label>Copiar plan<select required name="source"></select></label>${y}<button>Copiar y aplicar</button>`, h(n.querySelector("select"), e), n.onsubmit = (e) => {
					e.preventDefault(), this.save(t, {
						source_plan_id: p(n, "source"),
						reason: f(n, "reason")
					});
				}, u.append(n);
			}
		}
		return u.append(i), u;
	}
	async incidents(e, t) {
		let n = s("div"), r = await this.client.get("/incidents", {
			...e ? { lot_id: e } : {},
			...t ? { before: t } : {}
		});
		n.append(s("h3", r.data.length ? "Incidencias" : "Sin incidencias"));
		for (let e of r.data) {
			let t = s("div", void 0, "row");
			t.append(c(e.title, () => this.open(() => this.incident(e.id)), "link"), s("p", `${b[e.status]} · ${b[e.fact_status] || e.fact_status} · ${e.lots?.map((e) => e.code).join(", ") || ""}`)), e.new_evidence_since_closure && t.append(s("strong", "Nuevos datos tras el cierre")), n.append(t);
		}
		return r.next_before && n.append(c("Anteriores", () => this.open(() => this.incidents(e, r.next_before)))), n;
	}
	async incident(e, t) {
		let n = s("div"), r = `/incidents/${e}`, [{ data: i }, a] = await Promise.all([this.client.get(r), this.client.get(r + "/actions", {
			view: "current",
			...t ? { before: t } : {}
		})]);
		n.append(s("h3", i.title), s("p", i.description), s("p", b[i.fact_status] || i.fact_status));
		let o = s("form");
		o.innerHTML = "<label>Estado<select name=\"status\"><option value=\"open\">Abierta</option><option value=\"following\">En seguimiento</option><option value=\"closed\">Cerrada</option></select></label><button>Guardar estado</button>", o.querySelector("select").value = i.status, o.onsubmit = (e) => {
			e.preventDefault(), this.save(r + "/management", {
				status: f(o, "status"),
				expected_revision: i.revision
			}, "PATCH");
		}, n.append(o, s("h3", "Actuaciones"));
		for (let e of a.data) {
			let t = l(String(e.description)), i = s("form");
			i.innerHTML = "<label>Descripción<textarea required name=\"description\"></textarea></label><button>Corregir actuación</button>", i.querySelector("textarea").value = String(e.description), i.onsubmit = (t) => {
				t.preventDefault(), this.save(`${r}/actions/${e.action_id}`, {
					description: f(i, "description"),
					expected_revision: e.revision
				}, "PATCH");
			}, t.append(i), n.append(t);
		}
		let u = a.next_before;
		u && n.append(c("Actuaciones anteriores", () => this.open(() => this.incident(e, u))));
		let d = s("form");
		return d.innerHTML = "<label>Nueva actuación<textarea name=\"description\" required></textarea></label><button class=\"primary\">Anotar</button>", d.onsubmit = (e) => {
			e.preventDefault(), this.save(r + "/actions", { description: f(d, "description") });
		}, n.append(d), n;
	}
	link(e, t) {
		this.nav.append(c(e, () => this.open(t)));
	}
}, S = class extends x {
	home() {
		return this.cameras(this.config.chamber_code);
	}
}, C = class extends x {
	home() {
		return this.receive();
	}
	navigation() {
		this.link("Históricos", () => this.registrations()), this.link("Lotes", () => this.lotList());
	}
}, w = class extends x {
	home() {
		return this.lotList();
	}
}, T = class extends w {
	navigation() {
		this.link("Nuevo lote", () => this.receive()), this.link("Históricos", () => this.registrations()), this.link("Cámaras", () => this.cameras()), this.link("Incidencias", () => this.incidents());
	}
}, E = class extends HTMLElement {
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
		t.replaceChildren(s("style", a));
		let n = s("label", void 0, "field");
		n.append(s("span", "Conexión de Consignas"));
		let r = s("select");
		r.append(m("Seleccionar…", "")), this.entries.forEach((e) => r.append(m(e.title, e.entry_id))), r.value = this.config.entry_id || "", r.addEventListener("change", () => {
			this.change("entry_id", r.value), this.render();
		}), n.append(r), t.append(n);
		let i = (e, n) => {
			let r = s("label", void 0, "field");
			r.append(s("span", n));
			let i = s("input");
			return i.value = String(this.config[e] || ""), i.addEventListener("change", () => this.change(e, i.value)), r.append(i), t.append(r), i;
		};
		if (i("title", "Título"), this.config.type.endsWith("camera-card")) {
			let n = i("chamber_code", "Cámara"), r = s("datalist");
			r.id = "chambers", n.setAttribute("list", r.id), t.append(r), this.state && this.config.entry_id && new e(this.state, this.config.entry_id).get("/chambers", { per_page: 100 }).then((e) => {
				for (let t of e.data) r.append(m(String(t.name), String(t.code)));
			}).catch(() => {
				n.placeholder = "Configura primero la clave de operador";
			});
		}
		t.append(s("p", "La URL y la clave de operador se configuran en la integración. Las tarjetas vienen incluidas con Consignas.", "muted"));
	}
};
customElements.define("consignas-card-editor", E), customElements.define("consignas-camera-card", S), customElements.define("consignas-lot-card", C), customElements.define("consignas-movement-card", w), customElements.define("consignas-app-card", T);
var D = window;
D.customCards ||= [];
for (let [e, t, n] of o) D.customCards.push({
	type: e,
	name: t,
	description: n,
	preview: !0
});
