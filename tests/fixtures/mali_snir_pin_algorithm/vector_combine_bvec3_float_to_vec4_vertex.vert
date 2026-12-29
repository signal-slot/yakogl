precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec3 a_in0;
attribute float in1;
varying vec4 out0;


void main()
{
    bvec3 in0 = bvec3(a_in0);

    out0 = vec4(in0, in1);
    gl_Position = dEQP_Position;

}
