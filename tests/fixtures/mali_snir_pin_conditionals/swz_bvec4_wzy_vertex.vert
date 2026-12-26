precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec4 a_in0;
varying vec3 v_out0;
bvec3 out0;


void main()
{
    bvec4 in0 = bvec4(a_in0);

    out0 = in0.wzy;
    gl_Position = dEQP_Position;
v_out0 = vec3(out0);

}
