"use client";

import NextLink from "next/link";
import type { ComponentProps } from "react";
import { withChain } from "@/lib/chains";
import { useChainId } from "./chain-context";

/** Explicit network query parameters prevent another tab's selection leaking into this page. */
export default function ChainLink({ href, ...props }: ComponentProps<typeof NextLink>) {
  const chain = useChainId();
  const scoped = typeof href === "string" ? withChain(href, chain) : {
    ...href, query: { ...(typeof href.query === "object" ? href.query : {}), ...(chain ? { chain } : {}) },
  };
  return <NextLink href={scoped} {...props} />;
}
