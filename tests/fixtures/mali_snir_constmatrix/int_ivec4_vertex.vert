precision mediump float;
precision mediump int;
attribute highp vec4 dEQP_Position;
attribute vec4 a_in0;
varying float v_out0;
int out0;


int func (ivec4 a)
{
    return -(a.x + a.y + a.z + a.w);
}

void main()
{
    ivec4 in0 = ivec4(a_in0);

    out0 = func(in0);
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
