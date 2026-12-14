"use client";

import { useEffect, useRef, type ComponentPropsWithoutRef } from "react";

// The router can resolve a fragment before the corresponding Suspense boundary has streamed in.
export function LinkedSection({ id, ...props }: ComponentPropsWithoutRef<"section"> & { id: string }) {
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    if (window.location.hash === `#${id}`) section.current?.scrollIntoView();
  }, [id]);
  return <section ref={section} id={id} {...props} />;
}
