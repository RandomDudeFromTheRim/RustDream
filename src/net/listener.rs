use std::cell::RefCell;
use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::rc::Rc;

/// Listener shared by the VM and network loop on the VM thread. Accepted
/// connections belong to the network loop and outlive listener changes.
#[derive(Clone)]
pub(crate) struct WorldListener {
    bind_address: SocketAddr,
    bound: Rc<RefCell<Option<(TcpListener, SocketAddr)>>>,
}

impl WorldListener {
    pub(crate) fn bind(address: SocketAddr) -> io::Result<Self> {
        let listener = Self { bind_address: address, bound: Rc::new(RefCell::new(None)) };
        listener.change_port(Some(u32::from(address.port())))?;
        Ok(listener)
    }

    pub(crate) fn local_addr(&self) -> Option<SocketAddr> {
        self.bound.borrow().as_ref().map(|(_, address)| *address)
    }

    pub(crate) fn change_port(&self, port: Option<u32>) -> io::Result<u16> {
        let Some(port) = port else {
            drop(self.bound.replace(None));
            return Ok(0);
        };
        if let Some(address) = self.local_addr() {
            if port == 0 || port == u32::from(address.port()) {
                return Ok(address.port());
            }
        }
        // A failed change leaves the world closed to new connections.
        drop(self.bound.replace(None));
        let mut address = self.bind_address;
        address.set_port(port as u16);
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        self.bound.replace(Some((listener, address)));
        Ok(address.port())
    }

    pub(super) fn accept(&self) -> io::Result<Option<(TcpStream, SocketAddr)>> {
        let bound = self.bound.borrow();
        let Some((listener, _)) = bound.as_ref() else { return Ok(None) };
        match listener.accept() {
            Ok(connection) => Ok(Some(connection)),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }
}
