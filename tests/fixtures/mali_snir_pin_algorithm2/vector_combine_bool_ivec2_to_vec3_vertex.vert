precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
attribute vec2 a_in1;
varying vec3 out0;


void main()
{
    bool in0 = bool(a_in0);
ivec2 in1 = ivec2(a_in1);

    out0 = vec3(in0, in1);
    gl_Position = dEQP_Position;

}
