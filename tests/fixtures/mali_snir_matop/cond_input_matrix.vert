attribute highp vec4 dEQP_Position;
attribute float in0;

varying mediump float FragVarying;  // Necessary to reproduce.
void main()
{
    // Crashes with mat4 as well. Does not crash with vectors.
    mat2 projectionMatrix = mat2(0.0, 0.0, 0.0, 0.0);
    // Testing a non-constant variable is necessary.
    if (in0 == 1.0)
    {
        // Using the matrix variable appears necessary.
        projectionMatrix[0][0] = 1.0;
    }

    FragVarying = 1.0;
    // Referencing the matrix is necessary though clearly the compiler
    // doesn't realize the assignment is useless.
    gl_Position = dEQP_Position + vec4(projectionMatrix[1][0], 0.0, 0.0, 0.0);
}
