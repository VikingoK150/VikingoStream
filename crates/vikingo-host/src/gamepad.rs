use std::{
    net::{SocketAddr, UdpSocket},
    sync::Arc,
    thread::JoinHandle,
};
use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};
use vikingo_proto::input::Gamepad;
pub struct GamepadTarget {
    target: Xbox360Wired<Client>,
    notifications: Option<JoinHandle<()>>,
    udp: Arc<UdpSocket>,
    addr: SocketAddr,
}
impl GamepadTarget {
    pub fn new(udp: Arc<UdpSocket>, addr: SocketAddr) -> Result<Self, vigem_client::Error> {
        let client = Client::connect()?;
        let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
        target.plugin()?;
        target.wait_ready()?;
        println!("[host-gamepad] virtual Xbox 360 connected");
        let socket = udp.clone();
        let mut seq = 0u32;
        let notifications = match target.request_notification() {
            Ok(request) => Some(request.spawn_thread(move |_, data| {
                let _ = socket.send_to(
                    &vikingo_proto::v11::rumble_packet(seq, data.large_motor, data.small_motor),
                    addr,
                );
                seq = seq.wrapping_add(1);
            })),
            Err(error) => {
                eprintln!("[host-gamepad] rumble unavailable: {error}");
                None
            }
        };
        Ok(Self {
            target,
            notifications,
            udp,
            addr,
        })
    }
    pub fn update(&mut self, state: Gamepad) {
        if let Err(e) = self.target.update(&XGamepad {
            buttons: XButtons(state.buttons),
            left_trigger: state.lt,
            right_trigger: state.rt,
            thumb_lx: state.lx,
            thumb_ly: state.ly,
            thumb_rx: state.rx,
            thumb_ry: state.ry,
        }) {
            eprintln!("[host-gamepad] {e}");
        }
    }
}
impl Drop for GamepadTarget {
    fn drop(&mut self) {
        self.update(Gamepad::default());
        let _ = self.target.unplug();
        if let Some(worker) = self.notifications.take() {
            let _ = worker.join();
        }
        let _ = self
            .udp
            .send_to(&vikingo_proto::v11::rumble_packet(0, 0, 0), self.addr);
        println!("[host-gamepad] disconnected");
    }
}
