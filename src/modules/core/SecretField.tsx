import { useState } from "react";
import { AlertTriangle, Check } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { errorMessage } from "@/lib/ipc";
import { useSecretExists, useSecretMutations } from "@/modules/core/secrets";

/**
 * Write-only secret input. The value goes to the OS keychain via
 * `secret_set` and is never read back; we only show whether one is saved.
 * Every keychain failure (checking, saving, removing) is shown inline here and
 * as a toast, so a refused keychain never looks like "nothing saved".
 */
export function SecretField({
  name,
  label,
  placeholder,
  validate,
  normalize,
}: {
  name: string;
  label: string;
  placeholder?: string;
  /** A sentence explaining why the value can't be saved, or null when it is fine. */
  validate?: (value: string) => string | null;
  /** Applied to the trimmed value before saving (e.g. upper-casing an id). */
  normalize?: (value: string) => string;
}) {
  const exists = useSecretExists(name);
  const { save, remove } = useSecretMutations(name);
  const [value, setValue] = useState("");
  const [invalid, setInvalid] = useState<string | null>(null);
  const saved = exists.data === true;
  const problem = exists.error ?? save.error ?? remove.error;

  const submit = () => {
    const v = value.trim();
    if (!v) return;
    const why = validate?.(v) ?? null;
    setInvalid(why);
    if (why) return;
    remove.reset(); // only the latest action's error shows
    save.mutate(normalize ? normalize(v) : v, { onSuccess: () => setValue("") });
  };

  return (
    <div className="space-y-1">
      <div className="flex items-center gap-2">
        <label className="w-36 shrink-0 text-[12.5px] text-muted-foreground">{label}</label>
        <Input
          type="password"
          autoComplete="off"
          spellCheck={false}
          value={value}
          placeholder={saved ? "Saved — paste a new value to replace it" : placeholder}
          onChange={(e) => {
            setValue(e.target.value);
            setInvalid(null);
          }}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          className="h-8 flex-1 font-mono text-[12.5px]"
        />
        {saved && !value && (
          <span className="flex shrink-0 items-center gap-1 text-[12px] text-done">
            <Check className="size-3.5" /> Saved
          </span>
        )}
        {value ? (
          <Button size="sm" onClick={submit} disabled={save.isPending}>
            Save
          </Button>
        ) : (
          saved && (
            <Button size="sm" variant="ghost" onClick={() => {
              save.reset();
              remove.mutate();
            }} disabled={remove.isPending}>
              Remove
            </Button>
          )
        )}
      </div>
      {invalid && (
        <p className="ml-38 flex items-start gap-1.5 text-[12px] text-failed">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span>{invalid}</span>
        </p>
      )}
      {problem && (
        <p className="ml-38 flex items-start gap-1.5 text-[12px] text-failed">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span>
            {exists.error ? "Could not check the keychain. " : ""}
            {errorMessage(problem)}
          </span>
        </p>
      )}
    </div>
  );
}
