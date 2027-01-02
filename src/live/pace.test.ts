import { describe, expect, it } from "vitest";
import { Pace, type Second } from "./pace";

const easy: Second = { arrived: 30, dropped: 0, delay: 8 };
const hard: Second = { arrived: 55, dropped: 20, delay: 120 };
const still: Second = { arrived: 0, dropped: 0, delay: 0 };

const feed = (pace: Pace, second: Second, times: number) => {
  for (let i = 0; i < times; i += 1) pace.add(second);
  return pace.rate;
};

describe("the speed of the live screen", () => {
  it("starts at 30 and goes up to 60 on a strong laptop", () => {
    const pace = new Pace();
    expect(pace.rate).toBe(30);
    expect(feed(pace, easy, 4)).toBe(30);
    expect(feed(pace, easy, 1)).toBe(60);
  });

  it("drops back when the laptop struggles, and does not jump up and down", () => {
    const pace = new Pace();
    feed(pace, easy, 5);
    expect(feed(pace, hard, 2)).toBe(30);
    expect(feed(pace, easy, 60)).toBe(30);
    expect(feed(pace, easy, 70)).toBe(60);
  });

  it("stays at 30 on a weak laptop", () => {
    expect(feed(new Pace(), { arrived: 30, dropped: 3, delay: 50 }, 100)).toBe(30);
  });

  it("learns nothing from a still screen", () => {
    const pace = new Pace();
    expect(feed(pace, still, 100)).toBe(30);
    feed(pace, easy, 3);
    feed(pace, still, 10);
    expect(feed(pace, easy, 2)).toBe(60);
    expect(feed(pace, still, 100)).toBe(60);
  });

  it("forgives one slow second", () => {
    const pace = new Pace();
    feed(pace, easy, 5);
    feed(pace, hard, 1);
    expect(feed(pace, easy, 1)).toBe(60);
  });
});
