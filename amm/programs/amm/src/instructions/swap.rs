use anchor_lang::prelude::*;
use anchor_spl::token::{transfer, Mint, Token, TokenAccount, Transfer};

use crate::states::{AMMError, AMM};

#[derive(Accounts)]
pub struct Swap<'info> {
    #[account(
        mut,
        seeds=[b"amm", token_a_mint.key().as_ref(), token_b_mint.key().as_ref()],
        bump,
    )]
    pub amm: AccountLoader<'info, AMM>,

    #[account(
        mut,
        associated_token::mint = token_a_mint,
        associated_token::authority = signer
    )]
    pub token_a_account: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        associated_token::mint = token_b_mint,
        associated_token::authority = signer
    )]
    pub token_b_account: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        seeds = [b"reserve_a", token_a_mint.key().as_ref(), token_b_mint.key().as_ref()],
        bump,
        token::mint = token_a_mint,
        token::authority = pool_authority
    )]
    pub reserve_a: Box<Account<'info, TokenAccount>>,
    #[account(
        mut,
        seeds = [b"reserve_b", token_a_mint.key().as_ref(), token_b_mint.key().as_ref()],
        bump,
        token::mint = token_b_mint,
        token::authority = pool_authority
    )]
    pub reserve_b: Box<Account<'info, TokenAccount>>,

    /// CHECK: pool authority over token reserves and lp mint
    #[account(
        seeds=[b"authority", token_a_mint.key().as_ref(), token_b_mint.key().as_ref()], 
        bump
    )]
    pub pool_authority: UncheckedAccount<'info>,

    pub token_a_mint: Box<Account<'info, Mint>>,
    pub token_b_mint: Box<Account<'info, Mint>>,

    pub token_program: Program<'info, Token>,

    #[account(mut)]
    pub signer: Signer<'info>,
}

impl<'info> Swap<'info> {
    pub fn swap(&mut self, quantity: u64, is_a: bool, bumps: &SwapBumps) -> Result<()> {
        require!(quantity > 0, AMMError::InvalidQuantity);

        // input_reserve: reserve of the token being sent IN by the user
        // output_reserve: reserve of the token being sent OUT to the user
        // user_input_account: user's token account for the input token
        // user_output_account: user's token account for the output token
        let (input_reserve, output_reserve, user_input_account, user_output_account) = if is_a {
            (
                &self.reserve_a,
                &self.reserve_b,
                &self.token_a_account,
                &self.token_b_account,
            )
        } else {
            (
                &self.reserve_b,
                &self.reserve_a,
                &self.token_b_account,
                &self.token_a_account,
            )
        };

        // CONSTANT PRODUCT AMM
        // xy = k
        // (x + dx)(y - dy) = k
        // dy = y * dx / (x + dx)
        //
        // x = input_reserve (reserveIn)
        // y = output_reserve (reserveOut)
        // dx = quantity (amountIn)
        // dy = amount_out
        //
        // amountOut = (reserveOut * amountIn) / (reserveIn + amountIn)

        let amount_out = output_reserve
            .amount
            .checked_mul(quantity)
            .and_then(|p| p.checked_div(input_reserve.amount.checked_add(quantity)?))
            .ok_or(AMMError::ArithmeticOverflow)?;

        // Transfer input tokens from user to the correct input reserve
        let transfer_to_reserve = CpiContext::new(
            self.token_program.to_account_info(),
            Transfer {
                from: user_input_account.to_account_info(),
                to: input_reserve.to_account_info(),
                authority: self.signer.to_account_info(),
            },
        );

        transfer(transfer_to_reserve, quantity)?;

        let token_a_mint_key = self.token_a_mint.key();
        let token_b_mint_key = self.token_b_mint.key();

        let seeds: &[&[u8]; 4] = &[
            b"authority",
            token_a_mint_key.as_ref(),
            token_b_mint_key.as_ref(),
            &[bumps.pool_authority],
        ];

        let signer_seeds = &[&seeds[..]];

        // Transfer output tokens from the correct output reserve to user
        let transfer_to_user = CpiContext::new_with_signer(
            self.token_program.to_account_info(),
            Transfer {
                from: output_reserve.to_account_info(),
                to: user_output_account.to_account_info(),
                authority: self.pool_authority.to_account_info(),
            },
            signer_seeds,
        );

        transfer(transfer_to_user, amount_out)?;

        Ok(())
    }
}
