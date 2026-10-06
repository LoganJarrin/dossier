import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { api, useStudyMutation, type CoursesView } from "../../api";
import { CheckRow, DeleteButton, FormRow, H3, Table, Tag } from "../../components/ui";

type Practice = CoursesView["practice"];

/** The course with `albert = true`: an Albert.io set per unit, done before the summative (not as review). */
export function AlbertPanel({ units }: { units: Practice["albert"] }) {
  const add = useStudyMutation(api.albertAdd);
  const flags = useStudyMutation(api.albertFlags);
  const remove = useStudyMutation(api.albertDelete);
  const [draft, setDraft] = useState("");

  return (
    <>
      <H3 aside="before the summative, not as review">Albert.io sets</H3>
      <Table head={["unit", "before", "after", ""]}>
        {units.map((u) => (
          <tr key={u.id}>
            <td>{u.unit}</td>
            <td className="w-[64px]">
              <Checkbox
                aria-label={`${u.unit} set done before the assessment`}
                checked={u.before}
                onCheckedChange={(v) => flags.mutate({ id: u.id, before: v === true })}
              />
            </td>
            <td className="w-[64px]">
              <Checkbox
                aria-label={`${u.unit} set done after the assessment`}
                checked={u.after}
                onCheckedChange={(v) => flags.mutate({ id: u.id, after: v === true })}
              />
            </td>
            <td className="w-8 text-right">
              <DeleteButton title={`Remove ${u.unit}`} onClick={() => remove.mutate(u.id)} />
            </td>
          </tr>
        ))}
      </Table>
      <FormRow
        onSubmit={(e) => {
          e.preventDefault();
          if (draft.trim() !== "") add.mutate(draft, { onSuccess: () => setDraft("") });
        }}
      >
        <Input className="flex-1" placeholder="add a unit…" aria-label="New Albert.io unit" value={draft} onChange={(e) => setDraft(e.target.value)} />
        <Button type="submit" size="sm" variant="outline">
          Add unit
        </Button>
      </FormRow>
    </>
  );
}

/** The course with `weekly_sheet = true`: the ungraded weekly sheet, done or not, plus the topics it exposed. */
export function PhysicsPanel({ practice }: { practice: Practice }) {
  const set = useStudyMutation(api.physicsSheetSet);
  const { current, past } = practice;
  const [topics, setTopics] = useState(current.missTopics);
  useEffect(() => setTopics(current.missTopics), [current.missTopics]);

  const commit = () => {
    if (topics.trim() !== current.missTopics) set.mutate({ week: current.week, done: current.done, missTopics: topics });
  };

  return (
    <>
      <H3 aside={current.week}>Weekly sheet</H3>
      <CheckRow
        checked={current.done}
        onChange={(done) => set.mutate({ week: current.week, done, missTopics: topics })}
        label="Weekly sheet done"
        detail="mandatory despite being ungraded"
      />
      <Input
        className="mt-1"
        placeholder="topics it exposed"
        aria-label="Physics miss topics"
        value={topics}
        onChange={(e) => setTopics(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
      {past.length > 0 && (
        <Table>
          {past.map((s) => (
            <tr key={s.week}>
              <td className="micro-label w-[90px]">{s.week}</td>
              <td className="w-[90px]">{s.done ? <Tag tone="accent">done</Tag> : <Tag tone="outline">not done</Tag>}</td>
              <td className="text-muted-foreground">{s.missTopics}</td>
            </tr>
          ))}
        </Table>
      )}
    </>
  );
}
