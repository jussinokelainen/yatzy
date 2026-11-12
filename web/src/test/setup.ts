import '@testing-library/jest-dom/vitest'
import { cleanup } from '@testing-library/react'
import { afterEach } from 'vitest'

// React Testing Library can not clean up automatically without globals
afterEach(() => {
    cleanup()
})
