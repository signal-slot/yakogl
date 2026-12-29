precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute vec4 in0;
varying vec3 v_out0;
bvec3 out0;


void main()
{
    
    out0 = bvec3(in0);
    gl_Position = dEQP_Position;
v_out0 = vec3(out0);

}
