<!-- Save report…: PDF or HTML, which checks it charts and the PDF's page size, kept in settings, then Save. Opened from the
     Report tab (a folder's files) and from the Rules & checks panel (the files of the tab in front). -->
<script lang="ts">
  import { setSetting, settings } from '../settings.svelte';
  import { actions } from '../ui.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';

  let { of, anchor, onclose }: { of: 'folder' | 'tab'; anchor: HTMLElement; onclose: () => void } = $props();

  const formats = { pdf: 'PDF, to print and sign', html: 'HTML, to open in a browser' } as const;
  const charts = { failing: 'Checks that failed or warned', all: 'Every check', none: 'None' } as const;
  const papers = { letter: 'Letter', a4: 'A4' } as const;
  type Kept = typeof settings.exportReport;
  const pick = <K extends keyof Kept>(key: K, of: Record<string, string>): MenuItem[] =>
    Object.entries(of).map(([k, label]) => ({ label, radio: true, checked: settings.exportReport[key] === k, keep: true, data: { ['r' + key]: k }, run: () => setSetting('exportReport', { ...settings.exportReport, [key]: k as Kept[K] }) }));
  const items = $derived<MenuItem[]>([
    { heading: 'Save as' },
    ...pick('format', formats),
    { heading: 'Charts of' },
    ...pick('charts', charts),
    ...(settings.exportReport.format === 'pdf' ? [{ heading: 'Page' }, ...pick('paper', papers)] : []),
    { sep: true },
    { label: 'Save report…', data: { rsave: '' }, run: () => actions.saveCheckReport(of) },
  ]);
</script>

<Menu class="reportmenu" label="Save report" {anchor} {items} {onclose} />
