export class ShuffleQueue {
  private history: number[] = [];
  private upcoming: number[] = [];
  private current: number = -1;

  reset(current: number): void {
    this.history = [];
    this.upcoming = [];
    this.current = current;
  }

  canGoBack(): boolean { return this.history.length > 0; }

  previous(): number {
    if (!this.canGoBack()) return -1;
    this.upcoming.push(this.current);
    this.current = this.history.pop() as number;
    return this.current;
  }

  select(index: number): number {
    this.upcoming = this.upcoming.filter((value: number) => value !== index);
    return this.visit(index);
  }

  next(refill: (current: number) => number[]): number {
    if (!this.upcoming.length) this.upcoming = refill(this.current).reverse();
    if (!this.upcoming.length) return -1;
    return this.visit(this.upcoming.pop() as number);
  }

  private visit(index: number): number {
    if (this.current >= 0 && this.current !== index) {
      this.history.push(this.current);
      if (this.history.length > 10000) this.history.shift();
    }
    this.current = index;
    return index;
  }
}
