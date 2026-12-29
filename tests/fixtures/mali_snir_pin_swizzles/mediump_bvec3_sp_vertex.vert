precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec3 a_in0;
varying vec2 v_out0;
bvec2 out0;


void main()
{
    bvec3 in0 = bvec3(a_in0);

    out0 = in0.sp;
    gl_Position = dEQP_Position;
v_out0 = vec2(out0);

}
