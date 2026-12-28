precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
attribute float a_in1;
attribute float a_in2;
varying vec3 v_out0;
bvec3 out0;


void main()
{
    bool in0 = bool(a_in0);
bool in1 = bool(a_in1);
bool in2 = bool(a_in2);

    out0 = bvec3(in0, in1, in2);
    gl_Position = dEQP_Position;
v_out0 = vec3(out0);

}
