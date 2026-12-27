import { ApiError, api } from "@/api";
import { t } from "@/lang";

// Browsers speak in bytes, the server in base64url.
const toBytes = (text: string) => Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
const toText = (bytes: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");

type Known = { id: string; type: "public-key" }[];
const known = (list?: Known) => list?.map((one) => ({ ...one, id: toBytes(one.id) }));

/** Browsers say little on purpose. What they do say decides what helps. */
async function ask<T>(work: () => Promise<Credential | null>, adding: boolean): Promise<T> {
  let found: Credential | null = null;
  let why = "";
  try {
    found = await work();
  } catch (error) {
    why = error instanceof Error ? error.name : "";
    if (why === "AbortError") throw error;
  }
  if (found) return found as T;
  const known = why === "InvalidStateError" ? "account.passkeyThere" : why === "SecurityError" ? "account.passkeyAddress" : undefined;
  throw new ApiError(400, "", t(known ?? (adding ? "account.passkeyFailed" : "signin.passkeyFailed")));
}

/** Tells the password manager to forget a passkey that this server does not know. Not every browser can do that. */
async function forget(rpId: string, credentialId: string) {
  const signal = (PublicKeyCredential as unknown as { signalUnknownCredential?: (one: { rpId: string; credentialId: string }) => Promise<void> }).signalUnknownCredential;
  await signal?.call(PublicKeyCredential, { rpId, credentialId }).catch(() => {});
}

export async function addPasskey(name: string) {
  type Begin = { id: string; options: { publicKey: any } };
  const { id, options } = await api<Begin>("POST", "/account/passkeys");
  const { publicKey } = options;
  const made = await ask<PublicKeyCredential>(() =>
    navigator.credentials.create({
      publicKey: {
        ...publicKey,
        challenge: toBytes(publicKey.challenge),
        user: { ...publicKey.user, id: toBytes(publicKey.user.id) },
        excludeCredentials: known(publicKey.excludeCredentials),
      },
    }),
    true,
  );
  const answer = made.response as AuthenticatorAttestationResponse;
  const saved = api<{ recovery_codes: string[] | null }>("PUT", "/account/passkeys", {
    id,
    name,
    credential: {
      id: made.id,
      rawId: toText(made.rawId),
      type: made.type,
      extensions: {},
      response: { attestationObject: toText(answer.attestationObject), clientDataJSON: toText(answer.clientDataJSON) },
    },
  });
  // Otherwise the device would offer a passkey that does not work.
  saved.catch(() => forget(publicKey.rp.id, made.id));
  return saved;
}

let waiting: AbortController | undefined;

/** Whether the browser can offer passkeys in the field for the name, without a click on a button */
export const offersByItself = async () =>
  "PublicKeyCredential" in window && ((await PublicKeyCredential.isConditionalMediationAvailable?.().catch(() => false)) ?? false);

/**
 * Nobody has to enter a name, because the device knows which account a passkey belongs to. `name` only helps with
 * old security keys that do not. With `quiet`, the browser waits until somebody picks a passkey in the field.
 */
export async function signInWithPasskey(name: string, quiet = false) {
  // Browsers can only do one of these at a time.
  waiting?.abort();
  const mine = new AbortController();
  waiting = mine;
  const { id, options } = await api<{ id: string; options: { publicKey: any } }>("POST", "/session/passkey", { name });
  if (mine.signal.aborted) throw new DOMException("", "AbortError");
  const { publicKey } = options;
  const used = await ask<PublicKeyCredential>(
    () =>
      navigator.credentials.get({
        signal: mine.signal,
        ...(quiet && { mediation: "conditional" as const }),
        publicKey: { ...publicKey, challenge: toBytes(publicKey.challenge), allowCredentials: known(publicKey.allowCredentials) },
      }),
    false,
  );
  const answer = used.response as AuthenticatorAssertionResponse;
  try {
    await api("PUT", "/session/passkey", {
      id,
      credential: {
        id: used.id,
        rawId: toText(used.rawId),
        type: used.type,
        extensions: {},
        response: {
          authenticatorData: toText(answer.authenticatorData),
          clientDataJSON: toText(answer.clientDataJSON),
          signature: toText(answer.signature),
          userHandle: answer.userHandle && toText(answer.userHandle),
        },
      },
    });
  } catch (error) {
    if (error instanceof ApiError && error.code === "unknown_passkey") await forget(publicKey.rpId, used.id);
    throw error;
  }
}

export const stopWaiting = () => waiting?.abort();
