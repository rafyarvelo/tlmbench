<!-- Report as PDF…: which checks the report charts and its page size, kept in settings, then Save. Opened from the
     Report tab (a folder's files) and from the Rules & checks panel (the files of the tab in front). -->
<script lang="ts">
  import { setSetting, settings } from '../settings.svelte';
  import { actions } from '../ui.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';

  let { of, anchor, onclose }: { of: 'folder' | 'tab'; anchor: HTMLElement; onclose: () => void } = $props();

  const charts = { failing: 'Checks that failed or warned', all: 'Every check', none: 'None' } as const;
  const papers = { letter: 'Letter', a4: 'A4' } as const;
  const pick = (kv: Partial<typeof settings.exportReport>) => setSetting('exportReport', { ...settings.exportReport, ...kv });
  const items = $derived<MenuItem[]>([
    { heading: 'Charts of' },
    ...Object.entries(charts).map(([k, label]) => ({ label, radio: true, checked: settings.exportReport.charts === k, keep: true, data: { pdfcharts: k }, run: () => pick({ charts: k as keyof typeof charts }) })),
    { heading: 'Page' },
    ...Object.entries(papers).map(([k, label]) => ({ label, radio: true, checked: settings.exportReport.paper === k, keep: true, data: { pdfpaper: k }, run: () => pick({ paper: k as keyof typeof papers }) })),
    { sep: true },
    { label: 'Save as PDF…', data: { pdfsave: '' }, run: () => actions.checkReportPdf(of) },
  ]);
</script>

<Menu class="pdfmenu" label="Report as PDF" {anchor} {items} {onclose} />
