<script>
  import { device, value, act, nameOf, reachable, num, curveAdvisers } from '../lib/home.svelte.js';
  import { t } from '../../lib/i18n.svelte.js';
  import Icon from './Icon.svelte';

  let { id, name } = $props();

  const d = $derived(device(id));
  const ok = $derived(reachable(id));

  const isPac = $derived(!!d?.points?.some((p) => p.key === 'compressor_active'));
  const isCircuit = $derived(!isPac && !!d?.points?.some((p) => p.key === 'mode' && p.access?.write) && !!d?.points?.some((p) => p.key === 'comfort_temperature'));

  const alerts = $derived(isPac ? curveAdvisers().filter((a) => value(a.id, 'verdict') === 'changer' && value(a.id, 'message')) : []);

  const outside = $derived(value(id, 'outside_temperature'));
  const dhwTemp = $derived(value(id, 'dhw_temperature'));
  const compressorActive = $derived(value(id, 'compressor_active') === true);
  const compressorLoad = $derived(value(id, 'compressor_load'));

  const dhwTarget = $derived(value(id, 'dhw_target'));
  const dhwBoost = $derived(value(id, 'dhw_boost') === true);

  const roomTemp = $derived(value(id, 'room_temperature'));
  const supplyTemp = $derived(value(id, 'supply_temperature'));
  const mode = $derived(value(id, 'mode'));
  const comfort = $derived(value(id, 'comfort_temperature'));

  function pointOf(key) {
    return d?.points?.find((p) => p.key === key);
  }

  function numRange(p) {
    const kind = p?.kind ?? {};
    return { min: kind.min ?? null, max: kind.max ?? null, step: kind.step ?? 1 };
  }

  function clamp(v, r) {
    if (r.min != null) v = Math.max(r.min, v);
    if (r.max != null) v = Math.min(r.max, v);
    return v;
  }

  function enumValues(p) {
    return p?.kind?.values ?? [];
  }

  function setPoint(key, val, label) {
    if (!ok) return;
    act(`${id}/${key}`, val, label);
  }

  function nudgeDhw(delta) {
    const p = pointOf('dhw_target');
    const r = numRange(p);
    if (typeof dhwTarget !== 'number') return;
    const v = clamp(dhwTarget + delta * r.step, r);
    setPoint('dhw_target', v, t('maison.chauffage.consigne_ecs_action', { name: nameOf(id, name) }));
  }

  function setDhwBoost() {
    setPoint('dhw_boost', true, t('maison.chauffage.charge_unique_action', { name: nameOf(id, name) }));
  }

  function setComfort(delta) {
    const p = pointOf('comfort_temperature');
    const r = numRange(p);
    if (typeof comfort !== 'number') return;
    const v = clamp(comfort + delta * r.step, r);
    setPoint('comfort_temperature', v, t('maison.chauffage.consigne_confort_action', { name: nameOf(id, name) }));
  }

  const MODES = ['dhw', 'dhwAndHeating', 'standby'];
  const modeLabel = (m) => (MODES.includes(m) ? t(`maison.chauffage.mode_${m}`) : m);

  function setMode(m) {
    if (m === mode) return;
    setPoint('mode', m, t('maison.chauffage.mode_action', { name: nameOf(id, name), mode: modeLabel(m) }));
  }
</script>

<div class="heat" class:unreachable={!ok}>
  <div class="head">
    <span class="ico"><Icon name="fire" size={18} /></span>
    <div class="title">
      <h3>{nameOf(id, name)}</h3>
      {#if isPac}
        <span class="sub">{compressorActive ? t('maison.chauffage.compresseur_actif') : t('maison.chauffage.compresseur_arret')}{compressorActive && typeof compressorLoad === 'number' ? ` · ${compressorLoad}%` : ''}</span>
      {:else if isCircuit}
        <span class="sub">{t('maison.chauffage.circuit')}</span>
      {/if}
    </div>
  </div>

  {#if isPac}
    <div class="facts">
      <div class="fact">
        <small>{t('maison.chauffage.exterieur')}</small>
        <b class="num">{outside != null ? `${num(outside, outside % 1 ? 1 : 0)}°` : '—'}</b>
      </div>
      <div class="fact">
        <small>{t('maison.chauffage.ecs')}</small>
        <b class="num">{dhwTemp != null ? `${num(dhwTemp, dhwTemp % 1 ? 1 : 0)}°` : '—'}</b>
      </div>
    </div>
    <div class="row">
      <div class="ctrl">
        <span>{t('maison.chauffage.consigne_ecs')}</span>
        <div class="setpoint">
          <button onclick={() => nudgeDhw(-1)} aria-label={t('commun.clim.moins_chaud')}>−</button>
          <b class="num">{dhwTarget != null ? `${num(dhwTarget, dhwTarget % 1 ? 1 : 0)}°` : '—'}</b>
          <button onclick={() => nudgeDhw(1)} aria-label={t('commun.clim.plus_chaud')}>+</button>
        </div>
      </div>
      <button class="boost" onclick={setDhwBoost} disabled={dhwBoost} aria-pressed={dhwBoost}>
        <Icon name="flash" size={16} />{dhwBoost ? t('maison.chauffage.charge_unique_en_cours') : t('maison.chauffage.charge_unique')}
      </button>
    </div>
    {#each alerts as a (a.id)}
      <p class="advice"><b>{nameOf(a.id)}</b> · {value(a.id, 'message')}</p>
    {/each}
  {:else if isCircuit}
    <div class="facts">
      <div class="fact">
        <small>{t('maison.chauffage.piece')}</small>
        <b class="num">{roomTemp != null ? `${num(roomTemp, roomTemp % 1 ? 1 : 0)}°` : '—'}</b>
      </div>
      {#if supplyTemp != null}
        <div class="fact">
          <small>{t('maison.chauffage.depart')}</small>
          <b class="num">{num(supplyTemp, supplyTemp % 1 ? 1 : 0)}°</b>
        </div>
      {/if}
    </div>
    <div class="row">
      <div class="ctrl">
        <span>{t('maison.chauffage.mode')}</span>
        <div class="modes">
          {#each enumValues(pointOf('mode')) as m (m)}
            <button class:active={mode === m} onclick={() => setMode(m)}>{modeLabel(m)}</button>
          {/each}
        </div>
      </div>
    </div>
    <div class="row">
      <div class="ctrl">
        <span>{t('maison.chauffage.consigne_confort')}</span>
        <div class="setpoint">
          <button onclick={() => setComfort(-1)} aria-label={t('commun.clim.moins_chaud')}>−</button>
          <b class="num">{comfort != null ? `${num(comfort, comfort % 1 ? 1 : 0)}°` : '—'}</b>
          <button onclick={() => setComfort(1)} aria-label={t('commun.clim.plus_chaud')}>+</button>
        </div>
      </div>
    </div>
  {:else}
    <p class="muted">{t('maison.chauffage.inconnu')}</p>
  {/if}
</div>

<style>
  .heat {
    display: grid;
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--r-md);
    background: var(--surface-2);
  }
  .unreachable {
    opacity: 0.5;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .ico {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--warm-soft);
    color: var(--warm-ink);
  }
  .title {
    display: grid;
  }
  .title h3 {
    font-size: 16px;
    font-weight: 650;
  }
  .sub {
    font-size: 12.5px;
    color: var(--ink-3);
  }
  .advice {
    font-size: 12.5px;
    color: var(--warm-ink);
  }
  .facts {
    display: flex;
    gap: 14px;
    flex-wrap: wrap;
  }
  .fact {
    display: grid;
  }
  .fact small {
    font-size: 11px;
    color: var(--ink-3);
    font-weight: 650;
  }
  .fact b {
    font-size: 16px;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .ctrl {
    display: grid;
    gap: 6px;
  }
  .ctrl > span {
    font-size: 12.5px;
    color: var(--ink-2);
    font-weight: 600;
  }
  .setpoint {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .setpoint button,
  .modes button {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: none;
    background: var(--surface);
    color: var(--ink);
    font-size: 18px;
    cursor: pointer;
  }
  .setpoint b {
    min-width: 44px;
    text-align: center;
  }
  .modes {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .modes button {
    width: auto;
    padding: 0 10px;
    border-radius: 999px;
    font-size: 13px;
  }
  .modes button.active {
    background: var(--warm);
    color: #fff;
  }
  .boost {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: none;
    border-radius: 999px;
    padding: 8px 12px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .boost:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
