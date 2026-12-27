import type { Limits } from './api';

type Revision = { expected_revision: number };
type RouteRevision = Revision & { expected_route_revision: number };
type Movement = { quantity: string; destination_id: number; occurred_on: string };
export type Definition = { status: 'cancelled'; occurred_on: string } | ({ status: 'corrected' } & Movement);
export type Branch = 'moved' | 'remainder' | 'restored';
export type Descendant = Revision & {
    movement_id: number;
    definition: Definition;
    input?: { movement_id: number; branch: Branch };
};
export type ReferenceChoice = { chamber_id: number; lot_id: number };
type Note = { title: string; description: string; occurred_on: string };
type Named = { name: string; code: string };
export type Rule = {
    response: { severity: string; open_incident: boolean; recovery_minutes: number; title: string | null };
    metric: string;
    mode: string;
    duration_hours: string;
    window_hours: string | null;
    permitted_below: string;
    permitted_above: string;
};
export type Step = Limits & { name: string; duration_days: number | null; rules: Rule[] };
export type SensorRule = {
    key: string;
    metric: string;
    condition: string;
    sensor_id: number | null;
    minimum: string | null;
    maximum: string | null;
    duration_minutes: number;
    window_minutes: number | null;
    response: Rule['response'];
};
export type Gap = { from: string; to: string };
export type HistoricalMovement = {
    input: string | null;
    quantity: string | null;
    destination_id: number | null;
    occurred_on: string | null;
    position_confirmation: boolean;
};
export type RegistrationDocument = {
    code: string | null;
    quantity: string | null;
    received_on: string | null;
    destination_id: number | null;
    pending: string | null;
    current_confirmed: boolean;
    movements: HistoricalMovement[];
    gaps: Gap[];
};
type Publication = { title: string; steps: Step[] };
type Archive = `/${'chambers' | 'sensors'}/${number}/archive`;
type Entity = `/${'chambers' | 'sensors'}/${number}`;

// Request payloads before adding the UUID and the operator's reason.
export type Changes = {
    '/lots': { code: string; quantity: string; occurred_on: string };
    '/lot-registrations': Revision & { document: RegistrationDocument };
    '/plans': Named;
    '/chambers': Named & { kind: string };
    '/sensors': { name: string; source_id: number; entity_key: string; metric: string };
    [path: `/lot-registrations/${number}`]: Revision & { document: RegistrationDocument };
    [path: `/lot-registrations/${number}/publication`]: Revision;
    [path: `/lots/${number}`]: RouteRevision & { code: string };
    [path: `/lots/${number}/quantity`]: RouteRevision & { initial_quantity: string; descendants?: Descendant[] };
    [path: `/incidents/${number}`]: Revision;
    [path: `/plans/${number}`]: Revision & { name: string };
    [path: `/lots/${number}/intake`]: RouteRevision & {
        received_on?: string;
        destination_id?: number;
        descendants?: Descendant[];
    };
    [path: `/lots/${number}/history-knowledge`]: Revision & { gaps: Gap[] };
    [path: `/lot-portions/${number}/movements`]: Movement & { next_reference_lot_id?: number };
    [path: `/lot-portions/${number}/distributions`]: {
        expected_route_revision: number;
        occurred_on: string;
        allocations: { destination_id: number; quantity: string }[];
        next_reference_lot_id?: number;
    };
    [path: `/movements/${number}`]: RouteRevision &
        Partial<Definition> & { descendants?: Descendant[]; reference_choices?: ReferenceChoice[] };
    [path: `/chambers/${number}/manual-setpoints`]: Revision & { limits: Limits; starts_on: string; ends_on?: string };
    [path: `/chambers/${number}/manual-setpoint-withdrawals`]: Revision & { manual_id: number; ends_on: string };
    [path: `/chambers/${number}/plan`]: Publication | { source_plan_id: number };
    [path: `/chambers/${number}/alert-rule-versions`]: Revision & { rules: SensorRule[] };
    [path: `/plans/${number}/versions`]: Revision & Publication;
    [path: Entity]: Revision & { name: string };
    [path: Archive]: Revision;
    [path: `/sensors/${number}/mappings`]: Revision & {
        intervals: {
            chamber_id: number;
            position: number;
            certainty: string;
            evidence_note: string;
            starts_at: string | null;
            ends_at: string | null;
        }[];
    };
};
export type Incidents = {
    '/incidents': Note & { lot_id: number };
    [path: `/incidents/${number}`]: Revision & Note;
    [path: `/incidents/${number}/management`]: Revision & { status: string };
    [path: `/incidents/${number}/actions`]: { description: string };
    [path: `/incidents/${number}/actions/${string}`]: Revision & { description: string };
};
