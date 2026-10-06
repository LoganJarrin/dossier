import { PageHeader } from "@/components/dossier/PageHeader";
import { SETTINGS } from "@/app/registry";
import { Lazy } from "@/app/Lazy";

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="border-b py-6">
      <h2 className="micro-label mb-3">{title}</h2>
      {children}
    </section>
  );
}

export function SettingsPage() {
  return (
    <div>
      <PageHeader title="Settings" description="Appearance, repositories and connected accounts." />
      <div className="mx-auto max-w-[760px] px-6">
        {SETTINGS.map(({ title, Component }) => (
          <Section key={title} title={title}>
            <Lazy className="">
              <Component />
            </Lazy>
          </Section>
        ))}
      </div>
    </div>
  );
}
