// struct BuddyAllocator {}
//
// impl BuddyAllocator {
//     unsafe fn alloc(&mut self, size: usize) -> *mut u8 {
//         0 as *mut u8
//     }
//
//     unsafe fn dealloc(&mut self, ptr: *mut u8) {}
// }
// // qui
// //
//
// const VMA_MAX_ENTRIES: usize = 0x1000;
// type VMA = VirtualMemoryArea;
// struct VirtualMemoryArea {
//     start: usize,
//     size: usize,
//     entries: [Option<VMAE>; VMA_MAX_ENTRIES],
// }
//
// type VMAE = VirtualMemoryAreaEntry;
// struct VirtualMemoryAreaEntry {
//     start: usize,
//     size: usize,
//     permissions: VMAEP,
// }
//
// type VMAEP = VirtualMemoryAreaEntryPermissions;
// enum VirtualMemoryAreaEntryPermissions {
//     Read,
//     ReadWrite,
// }
//
// struct SortedFixedList<T, const N: usize> {
//     entries: [Option<T>; N],
//     len: usize,
// }
//
// impl<T, const N: usize> SortedFixedList<T, N> {
//     pub fn default() -> Self {
//         Self {
//             entries: [const { None }; N],
//             len: 0,
//         }
//     }
//
//     pub fn insert(&mut self, e: T) -> Result<(), ()> {
//         Ok(())
//     }
//
//     pub fn remove_index(&mut self, i: usize) -> Result<(), ()> {
//         Ok(())
//     }
// }
//

use core::panic;
use std::num::NonZeroU64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Node(NonZeroU64);

impl Node {
    const U20_MAX: u32 = (1 << 20) - 1;

    fn new(prev: Option<u32>, next: Option<u32>) -> Option<Self> {
        let p = Self::encode(prev)?;
        let n = Self::encode(next)?;

        let raw = (1u64 << 63) | (p << 21) | n;
        NonZeroU64::new(raw).map(Self)
    }

    fn encode(val: Option<u32>) -> Option<u64> {
        match val {
            Some(v) if v <= Self::U20_MAX => Some((v + 1) as u64),
            None => Some(0),
            _ => None,
        }
    }

    fn decode(bits: u64) -> Option<u32> {
        let v = (bits & 0x1F_FFFF) as u32;
        if v == 0 { None } else { Some(v - 1) }
    }

    fn next(self) -> Option<u32> {
        Self::decode(self.0.get())
    }
    fn prev(self) -> Option<u32> {
        Self::decode(self.0.get() >> 21)
    }
}

#[derive(Debug)]
struct BuddyAllocator<'a> {
    pub orders: [&'a mut [Option<Node>]; 4],
    pub orders_head: [Option<u32>; 4],
}

const PAGE_SIZE: u32 = 0x1000;

impl<'a> BuddyAllocator<'a> {
    pub fn alloc(&mut self, size: u32) -> Option<u32> {
        let mut pages = size / PAGE_SIZE;
        if size % PAGE_SIZE != 0 {
            pages += 1;
        }

        let mut smallest_order = None;

        for o in 0..4 {
            let order_size = 2u32.pow(o);

            if pages <= order_size {
                smallest_order = Some(o);
                break;
            }
        }

        let smallest_order = smallest_order?;

        if let Some(next) = self.orders_head[smallest_order as usize] {
            self.node_remove(next as usize, smallest_order as usize);

            let res = next as u32 * 2u32.pow(smallest_order) * PAGE_SIZE;

            return Some(res);
        }

        self.split(smallest_order + 1);

        if let Some(next) = self.orders_head[smallest_order as usize] {
            self.node_remove(next as usize, smallest_order as usize);

            let res = next as u32 * 2u32.pow(smallest_order) * PAGE_SIZE;

            return Some(res);
        }
        // split

        None
    }

    pub fn alloc_at(&mut self, ptr: u32, size: u32) -> Option<u32> {
        let mut smallest_order = None;

        for o in 0..4 {
            let order_size = 2u32.pow(o);

            let mut pages = (size + ptr % (order_size * PAGE_SIZE)) / PAGE_SIZE;
            if size % PAGE_SIZE != 0 {
                pages += 1;
            }
            if pages <= order_size {
                smallest_order = Some(o);
                break;
            }
        }

        let smallest_order = smallest_order?;

        println!("smallest_order {}", smallest_order);

        for o in (smallest_order + 1..4).rev() {
            println!("order {}", o);
            let entry_size = 2u32.pow(o) * PAGE_SIZE;
            let index_node = ptr / entry_size;

            self.split_node(index_node as usize, o as usize);
        }
        self.print();

        let entry_size = 2u32.pow(smallest_order) * PAGE_SIZE;
        if let Some(_) = self.orders[smallest_order as usize][ptr as usize / entry_size as usize] {
            self.node_remove((ptr / entry_size) as usize, smallest_order as usize);
            return Some(ptr);
        }

        None
    }

    pub fn dealloc(&mut self, ptr: u32, size: u32) {
        let mut order = None;

        for o in 0..4 {
            let order_size = 2u32.pow(o);
            let mut pages = (size + ptr % (order_size * PAGE_SIZE)) / PAGE_SIZE;
            if size % PAGE_SIZE != 0 {
                pages += 1;
            }

            if pages <= order_size {
                order = Some(o);
                break;
            }
        }

        let order = match order {
            Some(o) => o,
            None => return,
        };

        let index_node = ptr as u32 / (2u32.pow(order) * PAGE_SIZE);

        self.node_add(index_node as usize, order as usize);
    }

    pub fn coalesce(&mut self) {
        for index_order in 0..3 {
            for index_node in (0..(2u32.pow(4 - 1 - index_order))).step_by(2) {
                let left = self.orders[index_order as usize][index_node as usize];
                let right = self.orders[index_order as usize][index_node as usize + 1];
                if left.is_some() && right.is_some() {
                    self.node_remove(index_node as usize, index_order as usize);
                    self.node_remove(index_node as usize + 1, index_order as usize);
                    self.node_add(index_node as usize / 2, index_order as usize + 1);
                }
            }
        }
    }
    pub fn split(&mut self, order: u32) {
        match self.orders_head[order as usize] {
            Some(next) => {
                self.split_node(next as usize, order as usize);
                return;
            }
            None => {
                if order < 4 - 1 {
                    self.split(order + 1);
                }
            }
        }

        if let Some(next) = self.orders_head[order as usize] {
            self.split_node(next as usize, order as usize);
        }
    }

    pub fn split_node(&mut self, index_node: usize, index_order: usize) {
        assert!(index_order != 0);

        self.node_remove(index_node, index_order);
        self.node_add((index_node * 2) + 1, index_order - 1);
        self.node_add(index_node * 2, index_order - 1);
    }

    pub fn node_add(&mut self, index_node: usize, index_order: usize) {
        let node = Node::new(None, self.orders_head[index_order]);

        if let Some(prev_index) = self.orders_head[index_order] {
            let prev = &mut self.orders[index_order][prev_index as usize];
            *prev = Node::new(Some(index_node as u32), prev.unwrap().next());
        }

        self.orders[index_order][index_node] = node;

        self.orders_head[index_order] = Some(index_node as u32);
    }

    pub fn print(&self) {
        for (x, e) in self.orders.iter().enumerate() {
            println!("head {:?}", self.orders_head[x]);
            for (j, i) in e.iter().enumerate() {
                print!("row {} i {} ", x, j);
                match i {
                    Some(a) => {
                        println!("Some(prev {:?} next {:?})", a.prev(), a.next());
                    }
                    None => println!("None"),
                }
            }
            println!("");
        }
        println!("");
        println!("");
    }
    pub fn node_remove(&mut self, index_node: usize, index_order: usize) {
        // println!("node remove---------------------------");
        // self.print();
        // println!("node {} order {}", index_node, index_order);
        let node = self.orders[index_order][index_node].take();
        let node = node.unwrap();
        match node.prev() {
            Some(index) => {
                let prev = self.orders[index_order][index as usize].unwrap();
                self.orders[index_order][index as usize] = Node::new(prev.prev(), node.next());
            }
            None => {
                self.orders_head[index_order] = node.next();
            }
        }

        // println!("node {:?} {:?}", node.prev(), node.next());
        match node.next() {
            Some(index) => {
                let next = self.orders[index_order][index as usize].unwrap();
                self.orders[index_order][index as usize] = Node::new(node.prev(), node.prev());
            }
            None => {}
        }
        // println!("---------------------------");
        // self.print();
        // println!("node remove end---------------------------");
    }
}

fn main() {
    let mut a0: [Option<Node>; 8] = [const { None }; 8];
    let mut a1: [Option<Node>; 4] = [const { None }; 4];
    let mut a2: [Option<Node>; 2] = [const { None }; 2];
    let mut a3: [Option<Node>; 1] = [const { None }; 1];
    a3[0] = Node::new(None, None);

    println!("{:?}", size_of::<Node>());
    let mut orders: [&mut [Option<Node>]; 4] = [&mut a0, &mut a1, &mut a2, &mut a3];

    let mut buddy = BuddyAllocator {
        orders: orders,
        orders_head: [None, None, None, Some(0)],
    };

    buddy.print();
    let a = buddy.alloc_at(0x3000, 0x1000);
    println!("{:x}", a.unwrap());
    buddy.print();
    //
    // buddy.print();
    // for i in 0..8 {
    //     let a = buddy.alloc(10);
    //     println!("{:x}", a.unwrap());
    // }
    // buddy.print();
    // for i in 0..7 {
    //     buddy.dealloc(i * PAGE_SIZE, 10);
    // }
    // buddy.print();
    // buddy.coalesce();
    // buddy.print();
    return;

    let a = buddy.alloc(10);
    println!("{:x}", a.unwrap());
    buddy.print();
    buddy.dealloc(a.unwrap(), 10);
    println!("------");
    buddy.print();
    return;
    for i in 0..8 {
        buddy.dealloc(i * PAGE_SIZE, 10);
    }

    println!("{:?}", buddy);
    println!();
    println!();
    println!();
    println!();
    println!();
    println!();
    buddy.coalesce();
    println!("{:?}", buddy);
    println!("{:?} aaaaaa", buddy);
    let a = buddy.alloc(0x2000);
    println!("{:x}", a.unwrap());
    let a = buddy.alloc(0x1000);
    println!("{:x}", a.unwrap());
    println!("");
    println!("Hello, world!");
}
