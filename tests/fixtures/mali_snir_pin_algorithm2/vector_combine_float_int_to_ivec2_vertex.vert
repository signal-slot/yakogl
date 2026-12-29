precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float in0;
attribute float a_in1;
varying vec2 v_out0;
ivec2 out0;


void main()
{
    int in1 = int(a_in1);

    out0 = ivec2(in0, in1);
    gl_Position = dEQP_Position;
v_out0 = vec2(out0);

}
