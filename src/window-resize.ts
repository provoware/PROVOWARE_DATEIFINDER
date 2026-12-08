// Native window resizing is initiated synchronously from a primary pointer gesture.
export const resizeDirections = ["North","South","East","West","NorthEast","NorthWest","SouthEast","SouthWest"] as const;
export type ResizeDirection = typeof resizeDirections[number];

export function installWindowResize(
  container: HTMLElement,
  start: (direction: ResizeDirection) => Promise<void>,
  onError: (error: unknown) => void,
): () => void {
  const handle = (event: PointerEvent) => {
    if (!event.isPrimary || event.button !== 0 || event.pointerType === "touch") return;
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    const direction = resizeDirections.find((value) => value === target.dataset.resizeDirection);
    if (!direction) return;
    if (document.querySelector("dialog[open]")) return;
    event.preventDefault();
    event.stopPropagation();
    void start(direction).catch(onError);
  };
  container.addEventListener("pointerdown", handle);
  container.hidden = false;
  return () => {
    container.hidden = true;
    container.removeEventListener("pointerdown", handle);
  };
}
