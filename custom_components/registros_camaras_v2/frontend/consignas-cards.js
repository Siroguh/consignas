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
function n(e) {
	let t = e.command_id ?? e._command_id;
	if (typeof t != "string" || !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(t)) throw Error("Falta el identificador de operación. Abre de nuevo el formulario.");
	return t;
}
function r(e, t) {
	if (!["receipt", "review"].includes(String(t.kind)) || t.command_id !== n(e.data) || t.action !== e.path || t.method !== e.method.toLowerCase()) throw Error("No se pudo verificar el recibo. Reintenta la misma operación.");
}
var i = class {
	pending;
	storage;
	key;
	constructor(e, t) {
		this.storage = e, this.key = t;
		let r = e.getItem(t);
		if (r) {
			let e = JSON.parse(r);
			n(e.command.data), this.pending = e;
		}
	}
	freeze(e, t) {
		return this.pending || (n(e.data), this.pending = structuredClone({
			command: e,
			form: t,
			uncertain: !1
		}), this.save()), structuredClone(this.pending.command);
	}
	save() {
		this.storage.setItem(this.key, JSON.stringify(this.pending));
	}
	clear() {
		this.storage.removeItem(this.key), this.pending = void 0;
	}
	confirmReview() {
		if (!this.pending?.review) throw Error("No hay revisión pendiente.");
		let e = this.pending.review, t = e.input;
		if (n(t) !== n(this.pending.command.data)) throw Error("La revisión no pertenece a este borrador.");
		return this.pending.command.data = {
			...structuredClone(t),
			reviewed_changes: structuredClone(e.changes)
		}, delete this.pending.review, this.save(), structuredClone(this.pending.command);
	}
	async send(e) {
		if (!this.pending) throw Error("No hay operación pendiente.");
		let t = structuredClone(this.pending.command), n = this.pending.uncertain;
		this.pending.uncertain = !0, this.save();
		let i = await e.request(t.method, t.path, t.data);
		return i.ok ? (r(t, i.result), i.result.kind === "review" ? (this.pending.review = i.result, this.pending.uncertain = !1, this.save()) : this.clear(), i) : (!n && [
			400,
			401,
			403,
			404,
			409,
			413,
			422
		].includes(i.status) && this.clear(), i);
	}
};
function a(e, t) {
	let n = new URL(t, "https://consignas.invalid");
	if (n.origin !== "https://consignas.invalid" || !n.pathname.startsWith("/workspace/")) throw Error("Enlace fuera de Consignas.");
	let r = n.pathname.slice(10);
	for (let t of [...e].sort((e, t) => Number(e.method === "get") - Number(t.method === "get"))) {
		let e = t.method === "get" ? "" : t.method === "patch" ? "/edit" : t.method === "delete" ? "/restore" : "/new";
		if (e && !r.endsWith(e)) continue;
		let i = (e ? r.slice(0, -e.length) : r).split("/"), a = t.path.split("/");
		if (i.length !== a.length) continue;
		let o = {};
		if (a.every((e, t) => {
			if (!e.startsWith("{")) return e === i[t];
			let n = e.slice(1, -1);
			return (n === "action" ? /^[0-9a-f-]{36}$/i : /^[1-9][0-9]*$/).test(i[t]) ? (o[n] = i[t], !0) : !1;
		})) return {
			operation: t,
			parameters: o,
			query: Object.fromEntries(n.searchParams),
			form: !!e
		};
	}
	throw Error("Esta operación no está disponible para tu conexión.");
}
// integrations/home_assistant/cards/fields.ts
function o(e, t, n) {
	let r = document.createElement(e);
	return t !== void 0 && (r.textContent = t), n && (r.className = n), r;
}
function s(e, t, n = "") {
	let r = o("button", e, n);
	return r.type = "button", r.addEventListener("click", () => {
		t();
	}), r;
}
function c(e, t, n) {
	let r = t.map((t) => [t.name, l(e, t, n?.[t.name])]);
	return () => Object.fromEntries(r.map(([e, t]) => [e, t()]));
}
function l(e, t, n) {
	let r = n === void 0 ? t.value : n;
	if (t.kind === "hidden") return () => r;
	if (t.kind === "object" || t.kind === "list") {
		let i = o("fieldset");
		if (i.append(o("legend", t.label)), t.help && i.append(o("p", t.help, "muted")), e.append(i), t.kind === "object") {
			let e = o("input");
			e.type = "checkbox", e.checked = t.required || r !== null;
			let n = o("label");
			n.append(e, document.createTextNode(` Especificar ${t.label.toLowerCase()}`)), t.required || i.append(n);
			let a = o("fieldset");
			a.style.border = "0", a.disabled = !e.checked, a.hidden = !e.checked, i.append(a);
			let s = c(a, t.children, r && typeof r == "object" && !Array.isArray(r) ? r : void 0);
			return e.addEventListener("change", () => {
				a.disabled = !e.checked, a.hidden = !e.checked;
			}), () => e.checked ? s() : null;
		}
		let a = [], l = o("div");
		i.append(l);
		let u = (e, n) => {
			let r = o("div", void 0, "row"), i = o("h3", `${t.label}`);
			r.append(i);
			let u = {
				node: r,
				read: c(r, e, n)
			};
			a.push(u), r.append(s("Quitar fila", () => {
				a.splice(a.indexOf(u), 1), r.remove(), f();
			})), l.append(r), f();
		}, d = s("Añadir fila", () => u(t.children));
		i.append(d);
		let f = () => {
			d.disabled = t.constraints.max_items !== null && a.length >= t.constraints.max_items, a.forEach((e) => {
				let n = e.node.lastElementChild;
				n?.tagName === "BUTTON" && (n.disabled = t.required && a.length <= 1);
			});
		};
		return Array.isArray(n) ? n.forEach((e) => u(t.children, e)) : t.rows.length ? t.rows.forEach((e) => u(e)) : t.required && u(t.children), () => a.map((e) => e.read());
	}
	let i = o("label", void 0, "field");
	i.append(o("span", t.label + (t.required ? "" : " (opcional)")));
	let a;
	if (t.kind === "select" || t.kind === "lookup" && t.options.length) {
		let e = o("select");
		e.append(new Option("Seleccionar…", ""));
		for (let n of t.options) e.append(new Option(n.label, n.value));
		a = e;
	} else if (t.kind === "textarea") a = o("textarea");
	else {
		a = o("input"), a.type = ["decimal", "lookup"].includes(t.kind) ? "number" : t.kind, t.kind === "decimal" && (a.inputMode = "decimal");
		let e = t.constraints;
		for (let [t, n] of Object.entries({
			min: e.min,
			max: e.max,
			step: e.step,
			minlength: e.min_length,
			maxlength: e.max_length,
			pattern: e.pattern
		})) n !== null && a.setAttribute(t, String(n));
	}
	return a instanceof HTMLTextAreaElement && t.constraints.max_length !== null && (a.maxLength = t.constraints.max_length), a.required = t.required, a.value = r === null ? "" : String(r), i.append(a), t.help && i.append(o("small", t.help)), e.append(i), () => a.value === "" ? null : a.value;
}
// integrations/home_assistant/cards/style.ts
var u = "\n:host{display:block;color:var(--primary-text-color);font-family:var(--paper-font-body1_-_font-family,inherit)}\n*{box-sizing:border-box}ha-card{display:flex;flex-direction:column;max-height:var(--consignas-card-max-height,calc(100dvh - 140px));padding:18px;background:var(--ha-card-background,var(--card-background-color));border-radius:var(--ha-card-border-radius,12px)}\nh2{font-size:20px;margin:0 0 12px;font-weight:600}h3{font-size:16px;margin:18px 0 8px}p{line-height:1.5;margin:8px 0}small,.muted{color:var(--secondary-text-color);line-height:1.5}\n.toolbar,.actions,.nav{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}.nav{border-bottom:1px solid var(--divider-color);padding-bottom:12px}\nbutton,select,input,textarea{font:inherit;color:inherit}button{border:1px solid var(--divider-color);border-radius:8px;padding:10px 12px;min-height:44px;background:var(--secondary-background-color);cursor:pointer}button.primary{background:var(--primary-color);color:var(--text-primary-color,#fff);border-color:transparent}button:disabled{opacity:.5;cursor:default}button.link{border:0;background:none;color:var(--primary-color);padding:4px;text-align:left;overflow-wrap:anywhere;min-height:36px}\nbutton:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible,summary:focus-visible{outline:2px solid var(--primary-color);outline-offset:2px}\n.body{min-height:0;max-height:70vh;overflow:auto;overscroll-behavior:contain;padding:2px}.status{white-space:pre-wrap;overflow-wrap:anywhere}.error{color:var(--error-color,#b00020)}.success{color:var(--success-color,#168039)}\n.metrics{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;margin:14px 0}.metric{min-width:0;padding:12px;background:var(--secondary-background-color);border-radius:10px}.metric strong{display:block;font-size:26px;margin-top:6px;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}.metric small{display:block}\ndl{margin:8px 0}dl>div{padding:7px 0;border-bottom:1px solid var(--divider-color)}dt{font-weight:600;font-size:13px}dd{margin:4px 0;overflow-wrap:anywhere}ul,ol{padding-left:22px}li{margin:6px 0}table{border-collapse:collapse;min-width:100%;font-size:13px}th,td{text-align:left;padding:8px;border-bottom:1px solid var(--divider-color);vertical-align:top}.table{overflow:auto}summary{cursor:pointer;padding:8px 0}\n.technical{font-size:13px;color:var(--secondary-text-color);margin:8px 0}.numeric{white-space:nowrap;font-variant-numeric:tabular-nums}caption{text-align:left;color:var(--secondary-text-color);padding:8px 0}.table td{min-width:100px;max-width:320px;overflow-wrap:break-word}\nlabel.field{display:block;margin:12px 0}label.field>span{display:block;margin-bottom:5px;font-weight:600}input:not([type=checkbox]),textarea,select{width:100%;padding:10px;background:var(--card-background-color);border:1px solid var(--divider-color);border-radius:6px;min-height:44px}input[type=checkbox]{width:20px;height:20px;vertical-align:middle}textarea{resize:vertical;min-height:85px}fieldset{min-width:0;margin:12px 0;padding:12px;border:1px solid var(--divider-color);border-radius:8px}legend{font-weight:600}.row{padding:8px 0;border-bottom:1px solid var(--divider-color)}.sticky{position:sticky;bottom:0;background:var(--card-background-color);padding:10px 0;margin-bottom:0}.search{margin:8px 0}.badge{display:inline-block;border-radius:20px;padding:5px 10px;background:var(--secondary-background-color)}\n@media(max-width:500px){ha-card{padding:12px}.body{max-height:72vh}fieldset{padding:8px}.metric strong{font-size:22px}}\n";
// integrations/home_assistant/cards/presentation.ts
function d(e) {
	let t = String(e ?? "");
	if (!/^-?\d+(?:\.\d+)?$/.test(t)) return t || "No consta";
	let [n, r = ""] = t.split("."), i = n.replace(/\B(?=(\d{3})+(?!\d))/g, "."), a = r.replace(/0+$/, "");
	return a ? `${i},${a}` : i;
}
function f(e) {
	let t = /^(\d{4})-(\d{2})-(\d{2})$/.exec(e);
	return t ? `${t[3]}/${t[2]}/${t[1]}` : e;
}
function p(e) {
	if (!e.startsWith("sensor.")) return e;
	let t = e.slice(7);
	return `${t.endsWith("_temperature") ? "Temperatura" : t.endsWith("_humidity") ? "Humedad" : "Sensor"} · ${t.replace(/_(temperature|humidity)$/, "").replace(/^camara_/, "Cámara ").replace(/^secadero_/, "Secadero ").replaceAll("_", " ")}`;
}
var m = new Intl.NumberFormat("es-ES", { maximumFractionDigits: 2 }), h = [
	[
		"consignas-camera-card",
		"Consignas · Cámara",
		"Lecturas físicas, consignas, ocupación y plan de la cámara."
	],
	[
		"consignas-lot-card",
		"Consignas · Nuevo lote",
		"Recepción de lotes y acceso a sus fichas."
	],
	[
		"consignas-movement-card",
		"Consignas · Movimientos",
		"Ubicaciones, traslados, correcciones e historial."
	],
	[
		"consignas-app-card",
		"Consignas · Aplicación",
		"Cámaras, lotes, planes, incidencias y todas las operaciones."
	]
], g = class extends HTMLElement {
	static cardType = "consignas-app-card";
	static getConfigElement() {
		return document.createElement("consignas-card-editor");
	}
	static getStubConfig() {
		return {
			type: `custom:${this.cardType}`,
			entry_id: ""
		};
	}
	config;
	state;
	client;
	draft;
	operations = [];
	started = !1;
	generation = 0;
	timer;
	homeVisible = !1;
	busy = !1;
	view;
	status = o("p", "", "status");
	body = o("div", void 0, "body");
	toolbar = o("div", void 0, "toolbar");
	heading = o("h2", "Consignas");
	card = document.createElement("ha-card");
	live;
	search = "";
	constructor() {
		super(), this.attachShadow({ mode: "open" });
		let e = o("style", u);
		this.status.setAttribute("role", "status"), this.status.setAttribute("aria-live", "polite"), this.heading.tabIndex = -1, this.body.tabIndex = -1, this.card.append(this.heading, this.toolbar, this.status, this.body), this.shadowRoot.append(e, this.card);
	}
	setConfig(e) {
		if (!e || !e.type) throw Error("Configura el tipo de tarjeta.");
		JSON.stringify(this.config) !== JSON.stringify(e) && (this.config = { ...e }, this.started = !1, this.generation++, this.client = void 0, this.draft = void 0, this.heading.textContent = e.title || h.find(([t]) => e.type.endsWith(t))?.[1] || "Consignas", this.state && this.isConnected && this.start());
	}
	set hass(e) {
		this.state = e, this.client && (this.client.hass = e), this.updateLive(), !this.started && this.isConnected && this.start();
	}
	getCardSize() {
		return this.config?.type.endsWith("camera-card") ? 6 : 8;
	}
	connectedCallback() {
		!this.started && this.state && this.start(), this.timer = setInterval(() => {
			this.homeVisible && !this.busy && !this.draft?.pending && this.config?.type.endsWith("camera-card") && this.home();
		}, 6e4);
	}
	disconnectedCallback() {
		clearInterval(this.timer);
	}
	message(e, t = !1) {
		this.status.textContent = e, this.status.className = `status${t ? " error" : ""}`;
	}
	async task(e) {
		if (!this.busy) {
			this.busy = !0, this.card.setAttribute("aria-busy", "true");
			try {
				await e();
			} catch (e) {
				this.message(e instanceof Error ? e.message : String(e?.message || e), !0);
			} finally {
				this.busy = !1, this.card.removeAttribute("aria-busy"), !this.started && this.state && this.isConnected && (this.body.replaceChildren(), this.start());
			}
		}
	}
	async start() {
		if (!this.config || !this.state || this.started || this.busy) return;
		if (this.started = !0, !this.config.entry_id) {
			this.message("Selecciona la conexión de Consignas en el editor de esta tarjeta.");
			return;
		}
		let t = this.generation;
		await this.task(async () => {
			this.client = new e(this.state, this.config.entry_id), this.draft = new i(sessionStorage, `consignas:draft:${this.config.entry_id}:${this.config.type}:${this.config.chamber_id || this.config.chamber_code || ""}:${this.config.title || ""}`);
			let n = await this.client.get("/operations");
			if (t === this.generation) {
				if (n.protocol_version !== 1 || !Array.isArray(n.operations)) throw Error("La versión del servidor no es compatible.");
				this.operations = n.operations, this.navigation(), this.draft.pending ? (this.show(this.draft.pending.review ?? this.draft.pending.form, this.draft.pending.command.data), this.message(this.draft.pending.review ? "Hay una revisión pendiente de confirmación." : "Hay una operación pendiente. Reintenta para recuperar su recibo.")) : await this.loadHome();
			}
		}), this.operations.length || this.toolbar.replaceChildren(s("Reintentar conexión", () => (this.started = !1, this.start())));
	}
	async home() {
		await this.task(() => this.loadHome());
	}
	async loadHome() {
		this.draft?.pending ? this.show(this.draft.pending.review ?? this.draft.pending.form, this.draft.pending.command.data) : (this.message(""), this.homeVisible = !0, this.config.type.endsWith("camera-card") ? await this.camera() : this.config.type.endsWith("lot-card") ? this.show(await this.client.get("/forms/post-lots")) : this.config.type.endsWith("movement-card") ? await this.navigate("/workspace/lots") : this.menu());
	}
	navigation() {
		this.toolbar.replaceChildren(), this.draft?.pending || this.toolbar.append(s("Inicio", () => this.home()), s("Toda la aplicación", () => this.menu()));
	}
	menu() {
		if (this.draft?.pending) return;
		this.homeVisible = !1, this.live = void 0, this.view = void 0, this.message(""), this.navigation();
		let e = o("nav", void 0, "nav");
		e.setAttribute("aria-label", "Secciones de Consignas");
		for (let [t, n] of [
			["Lotes", "lots"],
			["Cámaras", "chambers"],
			["Planes", "plans"],
			["Incidencias", "incidents"],
			["Sensores", "sensors"]
		]) e.append(s(t, () => this.task(() => this.navigate(`/workspace/${n}`))));
		let t = o("input");
		t.type = "search", t.placeholder = "Buscar una operación…", t.setAttribute("aria-label", "Buscar una operación"), t.className = "search", t.value = this.search;
		let n = o("div"), r = () => {
			n.replaceChildren();
			let e = /* @__PURE__ */ new Map();
			for (let t of this.operations.filter((e) => `${e.title} ${e.group}`.toLocaleLowerCase().includes(this.search.toLocaleLowerCase()))) e.set(t.group, [...e.get(t.group) || [], t]);
			for (let [t, r] of e) {
				n.append(o("h3", t));
				let e = o("div", void 0, "actions");
				for (let t of r) e.append(s(t.title, () => this.task(async () => this.show(await this.client.get(`/forms/${t.id}`)))));
				n.append(e);
			}
		};
		t.addEventListener("input", () => {
			this.search = t.value, r();
		}), r(), this.body.replaceChildren(e, t, n);
	}
	async navigate(e) {
		if (e === "/operations" || e === "/") {
			this.menu();
			return;
		}
		let { operation: t, parameters: n, query: r, form: i } = a(this.operations, e);
		if (this.homeVisible = !1, this.live = void 0, i) this.show(await this.client.get(`/forms/${t.id}`, n));
		else {
			let t = new URL(e, "https://consignas.invalid").pathname;
			this.show(await this.client.get(t, r));
		}
	}
	show(e, t) {
		if (this.view = e, this.homeVisible = !1, this.live = void 0, this.body.replaceChildren(), this.navigation(), this.body.append(o("h3", String(e.title || "Consignas"))), typeof e.description == "string" && this.body.append(o("p", e.description, "muted")), typeof e.summary == "string" && this.body.append(o("p", e.summary, "muted")), e.kind === "form") this.form(e, t);
		else if (e.kind === "review") this.review(e);
		else {
			if ((e.fields || []).length) {
				let t = o("details");
				t.append(o("summary", "Filtros de consulta")), this.form({
					...e,
					kind: "form",
					method: "get",
					fields: e.fields
				}, void 0, t), this.body.append(t);
			}
			let t = Array.isArray(e.links) ? e.links : [];
			this.links(t.filter((e) => !e.write));
			let n = t.filter((e) => e.write);
			if (n.length > 1) {
				let e = o("details");
				e.append(o("summary", "Registrar o modificar datos")), this.links(n, e), this.body.append(e);
			} else this.links(n);
			if (this.content(e.content, this.body), e.details) {
				let t = o("details");
				t.append(o("summary", "Más información")), this.content(e.details, t), this.body.append(t);
			}
			this.links(e.pagination);
		}
		this.body.scrollTop = 0, this.heading.focus({ preventScroll: !0 });
	}
	links(e, t = this.body) {
		if (!Array.isArray(e)) return;
		let n = o("div", void 0, "actions");
		for (let t of e) typeof t.href == "string" && n.append(s(String(t.label || "Abrir"), () => this.task(() => this.navigate(String(t.href)))));
		n.childElementCount && t.append(n);
	}
	content(e, t) {
		if (e) {
			if (e.kind === "value") {
				let n = e.href ? s(e.text || "Ver", () => this.task(() => this.navigate(e.href)), "link") : o("span", e.text || "—");
				e.title && (n.title = e.title), t.append(n);
			} else if (e.kind === "record") {
				let n = o("dl");
				for (let t of e.entries || []) {
					let e = o("div");
					e.append(o("dt", t.label));
					let r = o("dd");
					this.content(t.content, r), e.append(r), n.append(e);
				}
				if (n.childElementCount && t.append(n), e.technical?.length) {
					let n = o("details", void 0, "technical");
					n.append(o("summary", "Detalles técnicos y referencias internas")), this.content({
						kind: "record",
						entries: e.technical
					}, n), t.append(n);
				}
			} else if (e.kind === "list") {
				if (!e.items?.length) {
					t.append(o("p", e.empty || "No hay registros.", "muted"));
					return;
				}
				let n = o("ul");
				for (let t of e.items) {
					let e = o("li");
					this.content(t, e), n.append(e);
				}
				t.append(n);
			} else if (e.kind === "table") {
				let n = o("div", void 0, "table");
				n.tabIndex = 0, n.setAttribute("role", "region"), n.setAttribute("aria-label", "Registros de la consulta; desplaza para ver todas las columnas");
				let r = o("table");
				r.append(o("caption", "Registros de la consulta"));
				let i = o("thead"), a = o("tr");
				for (let t of [...e.columns || [], { label: "Detalle" }]) {
					let e = o("th", t.label);
					e.scope = "col", a.append(e);
				}
				i.append(a), r.append(i);
				let c = o("tbody");
				for (let t of e.rows || []) {
					let n = o("tr");
					for (let [r, i] of t.cells.entries()) {
						let t = o("td");
						e.columns?.[r]?.numeric && (t.className = "numeric"), this.content(i, t), n.append(t);
					}
					let r = o("td");
					if (t.detail && (t.detail.entries?.length || t.detail.technical?.length || t.detail.kind !== "record")) {
						let e = o("details");
						e.append(o("summary", "Más información")), this.content(t.detail, e), r.append(e);
					}
					t.href && r.append(s("Abrir ficha", () => this.task(() => this.navigate(t.href)), "link")), n.append(r), c.append(n);
				}
				r.append(c), n.append(r), t.append(n);
			}
		}
	}
	form(e, t, n = this.body) {
		let r = o("form"), i = o("fieldset");
		i.style.border = "0", i.style.padding = "0";
		let a = e.fields, s = c(i, a, t);
		i.disabled = !!this.draft?.pending || e.blocked === !0;
		let l = o("div", void 0, "actions sticky"), u = o("button", this.draft?.pending ? "Reintentar la misma operación" : String(e.submit_label || (e.method === "get" ? "Consultar" : "Guardar cambios")), "primary");
		u.type = "submit", u.disabled = e.blocked === !0, l.append(u), r.append(i, l), n.append(r), r.addEventListener("submit", (t) => {
			t.preventDefault(), this.task(async () => {
				this.message(""), u.disabled = !0;
				try {
					let t = s();
					if (e.method === "get") {
						let n = {};
						for (let e of a) t[e.name] !== null && t[e.name] !== "" && (n[e.name] = e.kind === "datetime-local" ? `${t[e.name]}${String(t[e.name]).endsWith("Z") ? "" : "Z"}` : t[e.name]);
						let r = await this.client.get(String(e.action), n);
						this.show(r);
						return;
					}
					this.draft.pending || (t["command_id" in t ? "command_id" : "_command_id"] = crypto.randomUUID()), this.draft.freeze({
						method: String(e.method),
						path: String(e.action),
						data: t
					}, e), i.disabled = !0, await this.send();
				} finally {
					u.disabled = !1, i.disabled = !!this.draft?.pending || e.blocked === !0, u.textContent = this.draft?.pending ? "Reintentar la misma operación" : String(e.submit_label || "Guardar cambios"), this.navigation();
				}
			});
		});
	}
	review(e) {
		this.body.append(o("p", "Revisa estos cambios concretos en los movimientos posteriores antes de confirmar.")), this.content(e.content, this.body);
		let t = o("div", void 0, "actions sticky");
		t.append(s("Confirmar los cambios revisados", () => this.task(async () => {
			this.draft.confirmReview(), this.show(this.draft.pending.form, this.draft.pending.command.data), await this.send();
		}), "primary")), t.append(s("Volver al borrador", () => {
			let e = this.draft.pending;
			this.draft.clear(), this.show(e.form, e.command.data);
		})), this.body.append(t);
	}
	async send() {
		let e, n = this.generation;
		try {
			e = await this.draft.send(this.client);
		} catch (e) {
			throw this.navigation(), Error(`No hay confirmación. El borrador está guardado para reintentar sin duplicar. ${e instanceof Error ? e.message : ""}`);
		}
		if (n !== this.generation) return;
		if (!e.ok) {
			this.message(t(e), !0);
			return;
		}
		if (e.result.kind === "review") {
			this.show(e.result);
			return;
		}
		this.message("Operación guardada."), this.status.className = "status success", this.body.replaceChildren(o("p", "La aplicación ha confirmado la operación."));
		let r = String(e.result.destination || "/operations");
		this.body.append(s("Ver resultado", () => this.task(() => this.navigate(r)), "primary")), this.navigation();
	}
	async camera() {
		let e, t = 1;
		do {
			let n = (await this.client.get("/workspace/chambers", {
				per_page: 100,
				page: t
			})).data;
			if (e = n.data.find((e) => this.config.chamber_id ? e.id === this.config.chamber_id : e.code === this.config.chamber_code), e || !n.next_page_url) break;
			t++;
		} while (t <= 100);
		if (!e) throw Error("Selecciona una cámara existente en el editor. Esta cámara no está disponible en Consignas.");
		let n = Number(e.id);
		this.heading.textContent = this.config.title || String(e.name);
		let r = (await this.client.get(`/workspace/chambers/${n}/setpoint`)).data;
		if (!r.state || r.deferred) throw Error("La cámara está sincronizando. Actualiza en unos instantes.");
		let i = r.state;
		this.navigation(), this.body.replaceChildren(), this.live = o("div", void 0, "metrics"), this.body.append(this.live), this.updateLive(), this.body.append(o("span", {
			empty: "Cámara vacía",
			unassigned: "Sin plan aplicable",
			manual: "Consigna manual",
			automatic: "Consigna automática"
		}[String(i.mode)] || String(i.mode), "badge")), this.body.append(o("h3", "Consigna efectiva"));
		let c = i.applied;
		this.body.append(o("p", c ? `Temperatura: ${d(c.temperature_min)}–${d(c.temperature_max)} °C · Humedad: ${d(c.humidity_min)}–${d(c.humidity_max)} %` : "Sin consigna definida.")), i.next_stage_on && this.body.append(o("p", `Próximo cambio de etapa: ${f(String(i.next_stage_on))}`, "muted"));
		let l = i.participants || [], u = /* @__PURE__ */ new Map();
		await Promise.all(l.map(async (e) => {
			let t = await this.client.get(`/workspace/lots/${e.lot_id}`);
			u.set(Number(e.lot_id), String(t.data.data.code));
		})), this.body.append(o("h3", `Lotes presentes · ${l.length}`));
		let p = o("ul");
		l.length || this.body.append(o("p", "No hay lotes en esta cámara.", "muted"));
		for (let e of l) {
			let t = o("li"), n = e.lot_id === i.reference_lot_id ? " · Referencia" : "";
			t.append(s(`${u.get(Number(e.lot_id)) || "Lote sin código disponible"} · ${d(e.quantity)} piezas${n}`, () => this.task(() => this.navigate(`/workspace/lots/${e.lot_id}`)), "link")), p.append(t);
		}
		this.body.append(p);
		let m = o("div", void 0, "actions"), h = [
			["Ver cámara", `/workspace/chambers/${n}`],
			["Plan", `/workspace/chambers/${n}/plan`],
			["Historial de consignas", `/workspace/chambers/${n}/setpoint-history`],
			["Consigna manual", `/workspace/chambers/${n}/manual-setpoints/new`],
			...i.active_manual_id ? [["Volver a automático", `/workspace/chambers/${n}/manual-setpoint-withdrawals/new`]] : []
		];
		for (let [e, t] of h) try {
			a(this.operations, t), m.append(s(e, () => this.task(() => this.navigate(t))));
		} catch {}
		this.body.append(m, o("small", `Consignas consultadas: ${(/* @__PURE__ */ new Date()).toLocaleTimeString()}. Las lecturas físicas proceden de Home Assistant.`)), this.toolbar.append(s("Actualizar", () => this.home()));
	}
	updateLive() {
		if (this.live && this.state) {
			this.live.replaceChildren();
			for (let [e, t, n] of [[
				"Temperatura real",
				this.config?.temperature_entity,
				"°C"
			], [
				"Humedad real",
				this.config?.humidity_entity,
				"%"
			]]) {
				let r = t ? this.state.states[t] : void 0, i = o("div", void 0, "metric"), a = r && r.state !== "" && !["unavailable", "unknown"].includes(r.state) && Number.isFinite(Number(r.state));
				i.append(o("small", e), o("strong", a ? `${m.format(Number(r.state))} ${r.attributes.unit_of_measurement || n}` : "Sin lectura")), this.live.append(i);
			}
		}
	}
}, _ = class extends HTMLElement {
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
		}, e === "chamber_code" && delete this.config.chamber_id, this.dispatchEvent(new CustomEvent("config-changed", {
			detail: { config: this.config },
			bubbles: !0,
			composed: !0
		}));
	}
	render() {
		if (!this.config) return;
		let t = this.shadowRoot;
		t.replaceChildren(o("style", u));
		let n = o("label", void 0, "field");
		n.append(o("span", "Conexión de Consignas"));
		let r = o("select");
		r.append(new Option("Seleccionar…", "")), this.entries.forEach((e) => r.append(new Option(e.title, e.entry_id))), r.value = this.config.entry_id || "", r.addEventListener("change", () => {
			this.change("entry_id", r.value), this.render();
		}), n.append(r), t.append(n);
		let i = (e, n) => {
			let r = o("label", void 0, "field");
			r.append(o("span", n));
			let i = o("input");
			return i.value = String(this.config[e] || ""), i.addEventListener("change", () => this.change(e, i.value)), r.append(i), t.append(r), i;
		};
		if (i("title", "Título"), this.config.type.endsWith("camera-card")) {
			let n = i("chamber_code", "Cámara"), r = o("datalist");
			r.id = "chambers", n.setAttribute("list", r.id), t.append(r), this.state && this.config.entry_id && new e(this.state, this.config.entry_id).get("/workspace/chambers", { per_page: 100 }).then((e) => {
				for (let t of e.data.data) r.append(new Option(String(t.name), String(t.code)));
			}).catch(() => {
				n.placeholder = "Configura primero la clave de operador";
			});
			for (let [e, n] of [["temperature_entity", "Sensor físico de temperatura"], ["humidity_entity", "Sensor físico de humedad"]]) {
				let r = i(e, n), a = o("datalist");
				a.id = e, r.setAttribute("list", a.id), Object.keys(this.state?.states || {}).filter((e) => e.startsWith("sensor.")).forEach((e) => a.append(new Option(p(String(this.state.states[e].attributes.friendly_name || e)), e))), t.append(a);
			}
		}
		t.append(o("p", "La URL y la clave de operador se configuran en la integración. Las tarjetas vienen incluidas con Consignas.", "muted"));
	}
};
customElements.define("consignas-card-editor", _);
for (let [e] of h) {
	class t extends g {
		static cardType = e;
	}
	customElements.define(e, t);
}
var v = window;
v.customCards ||= [], h.forEach(([e, t, n]) => v.customCards.push({
	type: e,
	name: t,
	description: n,
	preview: !0
}));
