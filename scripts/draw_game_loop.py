#!/usr/bin/env python3
"""Render Trader's AppState transitions to an SVG beside this script."""

from pathlib import Path

from graphviz import Digraph


def build_diagram() -> Digraph:
    diagram = Digraph("trader_game_loop")
    diagram.attr(
        rankdir="TB",
        label="Trader — gameplay state transitions\n"
        "State requests take effect at the next Bevy StateTransition schedule\n"
        "Update: menu input, hover and sidebars → terminal drawing → player input\n"
        "PostUpdate: fit tooltip backgrounds after text layout",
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
            "MainMenu\nUpdate: button_system\nEnter: setup_main_menu\nExit: cleanup_menu",
            fillcolor="#F1F4F7",
        )
        navigation.node(
            "NewGame",
            "NewGame\nEnter: build_new_map → map_indexing\n"
            "then update_player_visibility\nStart in empty space",
            fillcolor="#F1F4F7",
        )
        navigation.node(
            "NextLevel",
            "NextLevel\nEnter: build_new_map → map_indexing\n"
            "then update_player_visibility\n"
            "Clear the old level and build the next map",
            fillcolor="#F1F4F7",
        )
        navigation.node("Exit", "Exit application", shape="oval", fillcolor="#F1F4F7")
        navigation.node("nav_input", "AwaitingInput\nSee turn loop", style="rounded,dashed,filled")
        navigation.node("nav_tick", "IncrementTime\nSee turn loop", style="rounded,dashed,filled")
        navigation.node("nav_ai", "RunAI\nSee turn loop", style="rounded,dashed,filled")

        for state in ("InventoryMenu", "DropCargo"):
            navigation.node(
                state,
                f"{state}\nEnter: setup_inventory_menu\n"
                "Update: inventory_menu_input\nthen refresh_cargo_labels",
                fillcolor="#F3EDFA",
            )

        with navigation.subgraph() as row:
            row.attr(rank="same")
            row.node("MainMenu")
            row.node("Exit")

        navigation.edge("MainMenu", "Exit", "Quit")
        navigation.edge("MainMenu", "NewGame", "New Game")
        navigation.edge("NewGame", "nav_tick")
        navigation.edge("nav_input", "NextLevel", "Enter wormhole")
        navigation.edge("NextLevel", "nav_tick")
        navigation.edge("nav_input", "InventoryMenu", "I: Cargo · G: Open loot")
        navigation.edge(
            "InventoryMenu",
            "nav_input",
            "Close, cancel, invalid loot,\nor no units picked up",
            constraint="false",
        )
        navigation.edge("InventoryMenu", "nav_ai", "Pick up cargo\n1 tick per unit")
        navigation.edge("InventoryMenu", "DropCargo", "D: Drop cargo")
        navigation.edge("DropCargo", "InventoryMenu", "Cancel or discard", constraint="false")

        with navigation.subgraph(name="cluster_next_level") as builders:
            builders.attr(
                label="NextLevel: map builders",
                fontname="sans-serif",
                color="#B5C2CF",
                style="rounded",
                margin="16",
            )
            builders.node(
                "ChooseMapBuilder",
                "Choose map builder\nOverride: TRADER_NEXT_MAP",
                shape="diamond",
                fillcolor="#F1F4F7",
            )
            builders.node(
                "EmptySpaceBuilder",
                "EmptySpaceBuilder\nStar system with planets, moons,\nand pirate encounters",
                fillcolor="#F1F4F7",
            )
            builders.node(
                "GraveyardBuilder",
                "GraveyardBuilder\nWrecks and asteroids, passive satellites,\nand a delayed pirate ambush",
                fillcolor="#F1F4F7",
            )
            builders.edge("ChooseMapBuilder", "EmptySpaceBuilder", "75% normally")
            builders.edge("ChooseMapBuilder", "GraveyardBuilder", "25% normally")
        navigation.edge("NextLevel", "ChooseMapBuilder", "Map generation", style="dashed")

    with diagram.subgraph(name="cluster_turn") as turn:
        turn.attr(
            label="Turn loop — automatic phases run on entry",
            fontname="sans-serif",
            color="#B5C2CF",
            style="rounded",
            margin="16",
        )
        phases = [
            ("IncrementTime", "increment_time\nthen spawn_due_ambush\nthen map_indexing"),
            (
                "RunAI",
                "map_indexing → update_player_visibility\n"
                "then pirate_ai → map_indexing\n"
                "Nearest reachable hostile within vision range\n"
                "Target ties prefer player\n"
                "Equal routes favor the more direct first step",
            ),
            ("RunCombat", "melee_combat_system"),
            ("RunDamage", "damage_system"),
            ("DeleteDead", "delete_the_dead → map_indexing"),
            ("RunTimers", "regen_health"),
        ]
        for state, systems in phases:
            turn.node(state, f"{state}\nEnter: {systems}", group="turn")
        turn.node(
            "AwaitingInput",
            "AwaitingInput\n"
            "Enter: map_indexing → complete_wreck_search\n"
            "Update: player_input (after drawing)\n"
            "Bumping a neutral blocker costs no turn",
        )
        turn.node("GameOver", "GameOver\nPlayer died", fillcolor="#FCEEEE")

        turn.edge("IncrementTime", "RunAI", "Still waiting", weight="10")
        turn.edge("IncrementTime", "AwaitingInput", "Ready to act")
        turn.edge("AwaitingInput", "RunAI", "Move, bump hostile, wait,\nor start wreck search (3 ticks)")
        for (source, _), (target, _) in zip(phases[1:], phases[2:]):
            label = "Player survived" if source == "DeleteDead" else ""
            turn.edge(source, target, label, weight="10")
        turn.node("loop_back", "IncrementTime\nBack to top", style="rounded,dashed,filled")
        turn.edge("RunTimers", "loop_back", "Next tick", weight="10")
        turn.edge("DeleteDead", "GameOver", "Player died")

    diagram.edge(
        "AwaitingInput:w",
        "nav_input:e",
        "Menu or level change",
        style="dashed",
        constraint="false",
    )

    with diagram.subgraph() as row:
        row.attr(rank="same")
        row.edge("MainMenu", "IncrementTime", style="invis")
    with diagram.subgraph() as row:
        row.attr(rank="same")
        row.edge("nav_input", "AwaitingInput", style="invis")

    return diagram


if __name__ == "__main__":
    output = Path(__file__).with_name("game_loop.svg")
    output.write_bytes(build_diagram().pipe(format="svg"))
    print(output)
