// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use sigmaos_audio_manager::parse_volume;

#[test]
fn parse_volume_handles_pactl_percentage_and_rejects_garbage() {
    // Arrange & Act & Assert
    assert_eq!(
        parse_volume("Volume: front-left: 42000 /  65% / -11.2 dB").unwrap(),
        65
    );
    assert!(parse_volume("no volume here").is_err());
}
