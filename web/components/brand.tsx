import Image from "next/image";
import Link from "next/link";

export function Brand() {
  return (
    <Link href="/" className="brand">
      <Image src="/assets/trace.png" alt="" width={34} height={34} unoptimized />
      Trace Explorer
    </Link>
  );
}
