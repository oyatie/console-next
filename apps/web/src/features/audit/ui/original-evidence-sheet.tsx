// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type SyntheticEvent } from "react";
import { t } from "@console/i18n";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { uploadTimestampedEvidence } from "../api";
import s from "./audit.module.css";

async function encoded(file: File) {
  const data = new Uint8Array(await file.arrayBuffer());
  const chunks: string[] = [];
  for (let index = 0; index < data.length; index += 8192) {
    chunks.push(String.fromCharCode(...data.subarray(index, index + 8192)));
  }
  return btoa(chunks.join(""));
}

export function OriginalEvidenceSheet({ close, registered }: { close: () => void; registered: (id: string) => void }) {
  const [title, setTitle] = useState("");
  const [reference, setReference] = useState("");
  const [document, setDocument] = useState<File>();
  const [token, setToken] = useState<File>();
  // The browser reports no change when a corrected file is chosen again under its own name, unless the field is empty by then.
  const empty = (e: SyntheticEvent<HTMLInputElement>) => { e.currentTarget.value = ""; };
  const invalidDocument = document && (!document.size || document.size > 16 * 1024 * 1024);
  const invalidToken = token && (!token.size || token.size > 128 * 1024);
  const command = useCommand({
    run: async (input: { title: string; reference: string; document: File; token: File }, key) => {
      const [original, proof] = await Promise.all([encoded(input.document), encoded(input.token)]);
      return uploadTimestampedEvidence(
        {
          title: input.title,
          source_reference: input.reference,
          original_base64: original,
          timestamp_token_base64: proof,
        },
        key,
      );
    },
    forget: true,
    invalidates: ["/api/v1/evidence/objects"],
    awaitFirstRead: true,
    onSuccess: (result) => {
      registered(result.object.id);
      close();
    },
    announce: (result) => t("audit.upload.saved", { code: result.object.code }),
  });
  const ready = title.trim() && reference.trim() && document && token && !invalidDocument && !invalidToken;
  return (
    <Composer
      open
      title={t("audit.upload.title")}
      action={{ kind: "evidenceOriginal", mode: "record" }}
      onClose={close}
      pending={command.isPending}
      dirty={Boolean(title || reference || document || token)}
      error={command.error}
      notice={<CommandError error={command.error} own={code => {
        if (code === "evidence_timestamp_invalid") return t("audit.upload.invalidTimestamp");
        if (code === "evidence_store_unavailable") return t("audit.vault.storageUnavailable");
      }} />}
      blocked={ready ? undefined : { reason: t("audit.upload.required") }}
      onSubmit={() => {
        if (ready && document && token)
          command.mutate({ title: title.trim(), reference: reference.trim(), document, token });
      }}
    >
      <Field required label={t("audit.upload.documentTitle")}>
        {(p) => <TextInput {...p} maxLength={200} value={title} onChange={(e) => setTitle(e.target.value)} />}
      </Field>
      <Field required label={t("audit.upload.source")} example={t("audit.upload.sourceHint")}>
        {(p) => <TextInput {...p} maxLength={120} value={reference} onChange={(e) => setReference(e.target.value)} />}
      </Field>
      <Field
        required
        label={t("audit.upload.original")}
        hint={document?.name}
        example={t("audit.upload.originalHint")}
        error={invalidDocument ? t("audit.upload.originalHint") : undefined}
      >
        {(p) => <TextInput {...p} type="file" className={s.fileField} onClick={empty} onDrop={empty} onChange={(e) => setDocument(e.target.files?.[0])} />}
      </Field>
      <Field
        required
        label={t("audit.upload.token")}
        hint={token?.name}
        example={t("audit.upload.tokenHint")}
        error={invalidToken ? t("audit.upload.tokenHint") : undefined}
      >
        {(p) => <TextInput {...p} type="file" className={s.fileField} onClick={empty} onDrop={empty} onChange={(e) => setToken(e.target.files?.[0])} />}
      </Field>
    </Composer>
  );
}
