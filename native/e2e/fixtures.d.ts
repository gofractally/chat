// Contracts of the scratch chain's Chat library (CHAT_LIB) and the pinned
// platform helpers. The browser compiler doesn't load either external tree.
import type { Browser, BrowserContext, Frame, Page } from "playwright-core";

export type Poll<T> = () => T | Promise<T>;
export type Found<T> = Exclude<T, null | undefined | false>;
export interface Viewport { width: number; height: number }
export interface Question {
    app: string; text: string; during: string; dock?: string;
    where: string; id: string; buttons: string[]; deadEnd?: boolean;
}
export interface Sheet {
    app: string; text: string; during: string; dock: string; button: string;
}
export interface ScratchDevice {
    page: Page;
    context: BrowserContext;
    label: string;
    account: string;
    log: string[];
    close(): Promise<void>;
}
export interface Device extends ScratchDevice {
    doing?: string;
    closed: boolean;
    watching?: Promise<void>;
    asked: Question[];
    answers: Record<string, string | RegExp>;
    atFirstMessage?: number;
    told?: number;
}
export interface MeteredDevice extends ScratchDevice {
    doing?: string;
    closed: boolean;
    tokens: Record<string, string>;
    seenTokens: Set<string>;
    pushed: {at: number; url: string}[];
    notApplied: string[];
    did: {at: number; actions: string}[];
    posts: Map<string, number>;
    answering?: Promise<void>;
    putOff?: number;
    chatToken?: string;
    vserverToken?: string;
    resourcesSaid?: boolean;
    opened: number;
    firstOpen?: number;
    keys?: QueryData["keys"];
}
export interface ChatLibrary {
    launch(options?: {args?: string[]}): Promise<Browser>;
    newDevice(browser: Browser, options: {label: string} & Partial<Viewport>): Promise<ScratchDevice>;
    signUp(d: ScratchDevice, name: string): Promise<void>;
    signIn(d: ScratchDevice, name: string): Promise<void>;
    openApp(d: ScratchDevice, app: string, options?:{path?: string}): Promise<Frame>;
    appFrame(d: ScratchDevice, app: string): Frame | undefined;
    testName(prefix: string): string;
    until<T>(label: string, probe: Poll<T>, ms?: number, every?: number): Promise<Found<T>>;
    sleep(ms: number): Promise<void>;
    originOf(app: string): string;
}
export interface Passkeys { asked: { op: string; rpId: string; ok: boolean }[] }
export interface Platform {
    'Supervisor/ui/e2e/first-contact.mjs': { firstContact(context: BrowserContext, engine: "chromium"|"webkit"): Promise<void> };
    'Vault/e2e/soft-passkey.mjs': { softPasskeys(context: BrowserContext, options: { prf: true }): Promise<Passkeys> };
    'Tokens/ui/e2e/names.mjs': {
        hashedName(prefix: string): string; readableName(prefix: string): string;
        kindOf(name: string): string; numberText(name: string): string;
    };
    'Home/ui/e2e/settings-steps.mjs': { openSettingsAt(page: Page, location: string): Promise<void>; leaveSettings(page: Page): Promise<void> };
}
export interface ActionTrace { inner?: { ActionTrace?: { action?: { service: string; method: string } } } }
export interface PushResponse { level?: string; outcome?: string; trace?: { actionTraces?: { innerTraces?: ActionTrace[] }[] } }
export interface QueryData {
    keys: { account: string; version: number; encKey: number[]; signKey: number[]; setAt: string } | null;
    inbox: { edges: { node: { id: string; from: string; size: number; expires: string } }[] };
}
export interface Resources { balance: string; balanceUnits: string; billingEvents: number }
export interface ResourceResponse { data?: { userResources: Resources }; errors?: Array<{message: string}> }

declare global {
    interface Window {
        __home?: {
            account?: string | null; store?: {read?: boolean}; device?: unknown; welcomeKnown?: string;
            active?: string; carried?: string; stray?: string; open?: string[]; frames?: string[];
        };
    }
}
