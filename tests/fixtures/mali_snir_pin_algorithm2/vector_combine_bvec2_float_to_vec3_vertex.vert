precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec2 a_in0;
attribute float in1;
varying vec3 out0;


void main()
{
    bvec2 in0 = bvec2(a_in0);

    out0 = vec3(in0, in1);
    gl_Position = dEQP_Position;

}
