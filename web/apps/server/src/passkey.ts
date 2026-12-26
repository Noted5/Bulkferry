import { ApiError, api } from "@/api";
import { t } from "@/lang";

// Browsers speak in bytes, the server in base64url.
const toBytes = (text: string) => Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
const toText = (bytes: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");

type Known = { id: string; type: "public-key" }[];
const known = (list?: Known) => list?.map((one) => ({ ...one, id: toBytes(one.id) }));

async function ask<T>(work: () => Promise<Credential | null>): Promise<T> {
  const found = await work().catch(() => null);
  if (!found) throw new ApiError(400, "", t("account.passkeyFailed"));
  return found as T;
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
  );
  const answer = made.response as AuthenticatorAttestationResponse;
  return api<{ recovery_codes: string[] | null }>("PUT", "/account/passkeys", {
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
}

export async function signInWithPasskey(name: string) {
  const { id, options } = await api<{ id: string; options: { publicKey: any } }>("POST", "/session/passkey", { name });
  const { publicKey } = options;
  const used = await ask<PublicKeyCredential>(() =>
    navigator.credentials.get({
      publicKey: { ...publicKey, challenge: toBytes(publicKey.challenge), allowCredentials: known(publicKey.allowCredentials) },
    }),
  );
  const answer = used.response as AuthenticatorAssertionResponse;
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
}
