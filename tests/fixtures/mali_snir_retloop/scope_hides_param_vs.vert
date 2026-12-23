#version 100
precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float v_out0;
int out0;

int func (int inp, int x) { { int x = 5; return inp + x - 5; } }

void main()
{
    int in0 = int(a_in0);

    out0 = func(in0, 42);
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
