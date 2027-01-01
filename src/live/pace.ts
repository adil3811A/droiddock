// Chooses how many pictures a second the live screen shows. It starts at 30,
// goes up to 60 when this computer handles that easily, and comes back down
// when it struggles.

export type Rate = 30 | 60;

/** How one second of the live screen went. */
export interface Second {
  /** Pictures that arrived. A still screen sends none, which says nothing. */
  arrived: number;
  /** Pictures that were too late to be shown. */
  dropped: number;
  /** How long a picture waited before it was shown, in milliseconds. */
  delay: number;
}

const EASY_SECONDS = 5;
const HARD_SECONDS = 2;
/** After a struggle, wait this many seconds before trying 60 again. */
const REST = 120;

export class Pace {
  rate: Rate = 30;
  private easy = 0;
  private hard = 0;
  private rest = 0;

  /** Returns the rate to use from now on. */
  add(second: Second): Rate {
    if (this.rest > 0) this.rest -= 1;
    const busy = second.arrived >= 15;
    const late = second.delay > 80 || second.dropped > second.arrived * 0.2;
    const light = second.delay < 25 && second.dropped <= 1;
    this.hard = busy && late ? this.hard + 1 : 0;
    if (busy) this.easy = light ? this.easy + 1 : 0;
    if (this.rate === 60 && this.hard >= HARD_SECONDS) {
      this.rate = 30;
      this.rest = REST;
      this.easy = 0;
    } else if (this.rate === 30 && this.easy >= EASY_SECONDS && this.rest === 0) {
      this.rate = 60;
      this.hard = 0;
    }
    return this.rate;
  }
}
