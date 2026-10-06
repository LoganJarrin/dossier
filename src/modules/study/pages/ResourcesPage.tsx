import { useState } from "react";
import { Pencil, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, useStudyContent, useStudyMutation, useStudyPlan, useToday, type ResourceLink } from "../api";
import { LinkList } from "../components/LinkList";
import { DeleteButton, H2, H3, StudyPage, selectClass } from "../components/ui";
import { PageCallout, usePageText } from "../content/pageText";
import { Pending } from "@/components/dossier/kit";


const SECTIONS: ResourceLink["section"][] = ["channel", "primary", "unit", "extra", "link"];

/** Every review source in one place, one teacher per course. Editable in place. */
export function ResourcesPage() {
  const today = useToday();
  const { data, error } = useStudyContent(today);
  const courses = useStudyPlan().data?.courses ?? [];
  const text = usePageText("resources");
  const [editing, setEditing] = useState(false);
  if (!data) return <Pending error={error} />;
  // One group per configured course, then SAT, unless the config orders them.
  const order = text.groups.length > 0 ? text.groups : [...courses.map((c) => c.kind), "sat"];
  const groups = order.map((grp) => ({ grp, title: grp === "sat" ? "SAT" : (courses.find((c) => c.kind === grp)?.name ?? grp) }));

  return (
    <StudyPage
      title="Resources"
      description={text.description ?? "One channel per course. Watch the unit before the assessment, not after."}
      actions={
        <Button size="sm" variant={editing ? "secondary" : "ghost"} onClick={() => setEditing((e) => !e)}>
          <Pencil /> {editing ? "Done" : "Edit"}
        </Button>
      }
    >
      {groups.map(({ grp, title }) => {
        const links = data.resources.filter((l) => l.grp === grp);
        const channel = links.find((l) => l.section === "channel");
        return (
          <section key={grp}>
            <H2 aside={channel ? <LinkList links={[channel]} /> : undefined}>{title}</H2>
            {editing ? (
              <Editor grp={grp} links={links} />
            ) : (
              <>
                {grp !== "sat" && <LinkList links={links.filter((l) => l.section === "primary")} />}
                {links.some((l) => l.section === "unit") && (
                  <>
                    <H3>By unit</H3>
                    <LinkList links={links.filter((l) => l.section === "unit")} />
                  </>
                )}
                {links.some((l) => l.section === "extra") && (
                  <>
                    <H3>Also</H3>
                    <LinkList links={links.filter((l) => l.section === "extra")} />
                  </>
                )}
                {grp === "sat" && <LinkList links={links.filter((l) => l.section === "link")} />}
              </>
            )}
          </section>
        );
      })}

      <PageCallout text={text.callout ?? null} />
    </StudyPage>
  );
}

function Editor({ grp, links }: { grp: ResourceLink["grp"]; links: ResourceLink[] }) {
  const save = useStudyMutation(api.resourceSave);
  const remove = useStudyMutation(api.resourceDelete);
  const nextOrd = links.reduce((m, l) => Math.max(m, l.ord + 1), 0);
  return (
    <div className="space-y-1.5">
      {links.map((l) => (
        <EditRow key={l.id} link={l} onSave={(next) => save.mutate(next)} onDelete={() => remove.mutate(l.id)} />
      ))}
      <Button
        size="sm"
        variant="ghost"
        onClick={() =>
          save.mutate({
            id: 0,
            grp,
            section: grp === "sat" ? "link" : "unit",
            label: "New link",
            url: "https://",
            note: "",
            ord: nextOrd,
          })
        }
      >
        <Plus /> Add link
      </Button>
    </div>
  );
}

function EditRow({ link, onSave, onDelete }: { link: ResourceLink; onSave: (l: ResourceLink) => void; onDelete: () => void }) {
  const [draft, setDraft] = useState(link);
  const commit = (next: ResourceLink = draft) => {
    if (JSON.stringify(next) !== JSON.stringify(link)) onSave(next);
  };
  return (
    <div className="flex items-center gap-2">
      <select
        className={selectClass}
        aria-label="Section"
        value={draft.section}
        onChange={(e) => {
          const next = { ...draft, section: e.target.value as ResourceLink["section"] };
          setDraft(next);
          commit(next);
        }}
      >
        {SECTIONS.map((s) => (
          <option key={s}>{s}</option>
        ))}
      </select>
      <Input className="w-[200px]" aria-label="Label" value={draft.label} onChange={(e) => setDraft({ ...draft, label: e.target.value })} onBlur={() => commit()} />
      <Input className="flex-1" aria-label="URL" value={draft.url} onChange={(e) => setDraft({ ...draft, url: e.target.value })} onBlur={() => commit()} />
      <Input className="w-[180px]" aria-label="Note" placeholder="note" value={draft.note} onChange={(e) => setDraft({ ...draft, note: e.target.value })} onBlur={() => commit()} />
      <DeleteButton title="Remove link" onClick={onDelete} />
    </div>
  );
}
