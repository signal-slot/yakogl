precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
attribute vec2 a_in1;
attribute float a_in2;
varying mat2 out0;


void main()
{
    int in0 = int(a_in0);
ivec2 in1 = ivec2(a_in1);
int in2 = int(a_in2);

    out0 = mat2(in0, in1, in2);
    gl_Position = dEQP_Position;

}
