# Visual Guide: puml/nwdiag (.puml) — Network topology
Best for: network zone maps, DMZ/internal segmentation, server placement, cloud VPCs.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg

Structure (one statement per line; everything ends with ;):
  network <name> {
    address = "10.0.1.0/24";              ' the subnet
    <node> [address = "10.0.1.10"];       ' a node and its address
  }
  A node listed in two networks is drawn joining them (a router, a firewall).
  group <name> { <node>; <node>; }        ' box around members of ONE network
Node shapes: [shape = database | cloud | node]; [description = "text"] renames a node.

Pitfalls:
  - Put each attribute and node on its own line, or the parser stops.
  - Cap at about 6 nodes per network; more makes the figure too tall.

Example (diagrams/topology.puml):
  @startnwdiag
  nwdiag {
    network dmz {
      address = "203.0.113.0/24";
      lb  [address = "203.0.113.1", shape = cloud, description = "Load balancer"];
      web [address = "203.0.113.10", description = "Web server"];
    }
    network internal {
      address = "10.0.0.0/24";
      web [address = "10.0.0.10"];
      app [address = "10.0.0.20", description = "Application"];
      db  [address = "10.0.0.30", shape = database, description = "Database"];
    }
  }
  @endnwdiag
