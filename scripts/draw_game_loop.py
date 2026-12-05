#!/usr/bin/env python3
"""Render Trader's AppState transitions to an SVG beside this script."""

from pathlib import Path

from graphviz import Digraph


def build_diagram() -> Digraph:
    diagram = Digraph("trader_game_loop")
    diagram.attr(
        rankdir="TB",
        label="Trader — gameplay state transitions\n"
        "State requests take effect at the next Bevy StateTransition schedule",
        labelloc="t",
        fontname="sans-serif",
        fontsize="17",
        bgcolor="white",
        pad="0.28",
        nodesep="0.45",
        ranksep="0.55",
    )
    diagram.attr(
        "node",
        shape="box",
        style="rounded,filled",
        fillcolor="#EDF4FF",
        color="#526981",
        fontname="sans-serif",
        fontcolor="#172B42",
        margin="0.18,0.10",
    )
    diagram.attr(
        "edge",
        color="#526981",
        fontcolor="#334A63",
        fontname="sans-serif",
        fontsize="10",
        arrowsize="0.75",
    )

    diagram.attr(newrank="true")
    with diagram.subgraph(name="cluster_navigation") as navigation:
        navigation.attr(
            label="Menus and level changes",
            fontname="sans-serif",
            color="#B5C2CF",
            style="rounded",
            margin="16",
        )
        navigation.node(
            "MainMenu",
            "MainMenu\nbutton_system\nEnter: setup_main_menu\nExit: cleanup_menu",
            fillcolor="#F1F4F7",
        )
        navigation.node("NewGame", "NewGame\nEnter: build_new_map", fillcolor="#F1F4F7")
        navigation.node("NextLevel", "NextLevel\nEnter: build_new_map", fillcolor="#F1F4F7")
        navigation.node("Exit", "Exit application", shape="oval", fillcolor="#F1F4F7")
        navigation.node("nav_input", "AwaitingInput\nSee turn loop", style="rounded,dashed,filled")
        navigation.node("nav_tick", "IncrementTime\nSee turn loop", style="rounded,dashed,filled")
        navigation.node("nav_ai", "RunAI\nSee turn loop", style="rounded,dashed,filled")

        for state in ("InventoryMenu", "DropCargo"):
            navigation.node(
                state,
                f"{state}\nEnter: setup_inventory_menu\n"
                "inventory_menu_input\nthen refresh_cargo_labels",
                fillcolor="#F3EDFA",
            )

        with navigation.subgraph() as row:
            row.attr(rank="same")
            row.node("MainMenu")
            row.node("Exit")
            row.node("nav_input")

        navigation.edge("MainMenu", "Exit", "Quit")
        navigation.edge("MainMenu", "NewGame", "New Game")
        navigation.edge("NewGame", "nav_tick")
        navigation.edge("nav_input", "NextLevel", "Enter wormhole")
        navigation.edge("NextLevel", "nav_tick")
        navigation.edge("nav_input", "InventoryMenu", "I: Cargo · G: Pickup")
        navigation.edge(
            "InventoryMenu", "nav_input", "Close, cancel, or\nno units picked up", constraint="false"
        )
        navigation.edge("InventoryMenu", "nav_ai", "Pick up cargo")
        navigation.edge("InventoryMenu", "DropCargo", "D: Drop cargo")
        navigation.edge("DropCargo", "InventoryMenu", "Cancel or discard", constraint="false")

    with diagram.subgraph(name="cluster_turn") as turn:
        turn.attr(
            label="Turn loop",
            fontname="sans-serif",
            color="#B5C2CF",
            style="rounded",
            margin="16",
        )
        phases = [
            ("IncrementTime", "increment_time"),
            ("RunAI", "pirate_ai"),
            ("RunCombat", "melee_combat_system"),
            ("RunDamage", "damage_system"),
            ("DeleteDead", "delete_the_dead"),
            ("RunTimers", "regen_health"),
        ]
        for state, system in phases:
            turn.node(state, f"{state}\n{system}", group="turn")
        turn.node("AwaitingInput", "AwaitingInput\nplayer_input\nEnter: complete_wreck_search")
        turn.node("GameOver", "GameOver\nPlayer died", fillcolor="#FCEEEE")

        turn.edge("IncrementTime", "RunAI", "Still waiting", weight="10")
        turn.edge("IncrementTime", "AwaitingInput", "Ready to act")
        turn.edge("AwaitingInput", "RunAI", "Move, attack, wait,\nor search wreck")
        for (source, _), (target, _) in zip(phases[1:], phases[2:]):
            label = "Player survived" if source == "DeleteDead" else ""
            turn.edge(source, target, label, weight="10")
        turn.node("loop_back", "IncrementTime\nBack to top", style="rounded,dashed,filled")
        turn.edge("RunTimers", "loop_back", "Next tick", weight="10")
        turn.edge("DeleteDead", "GameOver", "Player died")

    with diagram.subgraph() as row:
        row.attr(rank="same")
        row.edge("MainMenu", "IncrementTime", style="invis")

    return diagram


if __name__ == "__main__":
    output = Path(__file__).with_name("game_loop.svg")
    output.write_bytes(build_diagram().pipe(format="svg"))
    print(output)
