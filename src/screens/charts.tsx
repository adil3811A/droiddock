import { chartTop } from "../format";

const POINTS = 40;

/** The line of a chart, in a box 300 wide and 54 high. Newest on the right. */
export function linePoints(values: number[], top: number): string {
  return values
    .map((value, i) => {
      const x = 300 - ((values.length - 1 - i) * 300) / (POINTS - 1);
      const y = 52 - (Math.min(value, top) / top) * 48;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

interface Props {
  label: string;
  unit: string;
  values: number[];
  /** Fixed for a percentage. Otherwise it grows with the values. */
  top?: number;
}

export function Chart({ label, unit, values, top }: Props) {
  const line = top ?? chartTop(values, 128);
  const last = values.at(-1);
  const now = last === undefined ? "–" : Math.round(last).toString();
  return (
    <div class="chart">
      <div class="chart-head">
        <span>{label}</span>
        <span class="chart-now">
          {now}
          <span>{` ${unit}`}</span>
        </span>
      </div>
      <svg
        role="img"
        aria-label={`${label} over the last minute, now ${now} ${unit}`}
        viewBox="0 0 300 54"
        preserveAspectRatio="none"
      >
        <path class="chart-edge" d="M0 52H300M0 4H300" />
        <polyline class="chart-line" points={linePoints(values, line)} />
      </svg>
      <div class="chart-foot">
        <span>Last minute</span>
        <span>{`Top line ${line}${unit === "%" ? "%" : ` ${unit}`}`}</span>
      </div>
    </div>
  );
}
