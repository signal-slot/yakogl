precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float in0;
attribute float in1;
attribute float in2;
varying vec3 v_out0;
bvec3 out0;


void main()
{
    
    out0 = bvec3(in0, in1, in2);
    gl_Position = dEQP_Position;
v_out0 = vec3(out0);

}
