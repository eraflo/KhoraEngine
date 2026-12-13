// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Copies made off the frame: the requests the runner files, the passes making
//! them on their device's kind of work, and the boundary landing them.

mod chain;
mod chained_requests;
mod copies;
mod copy_device;
mod copy_pass;
mod copy_request;
mod intake;
mod landed_tickets;
mod made_copy;
mod made_off_frame;
mod pending_copies;
mod request_hold;
mod requests_out;
mod ticket;

pub(in crate::residency::runner) use chain::chain;
pub use chained_requests::ChainedRequests;
pub use copies::Copies;
pub use copy_device::CopyDevice;
pub use copy_pass::CopyPass;
pub use copy_request::{CopyRequest, COPY_BACKLOG};
pub use intake::take_in_copies;
pub use landed_tickets::LandedTickets;
pub use made_copy::MadeCopy;
pub use made_off_frame::MadeOffFrame;
pub use pending_copies::PendingCopies;
pub(crate) use request_hold::RequestHold;
pub(crate) use requests_out::RequestsOut;
pub use ticket::Ticket;
