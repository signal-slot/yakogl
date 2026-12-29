precision mediump float;
attribute highp vec4 dEQP_Position;
attribute vec3 a_in0;
varying float v_out0;
bool out0;


bool func (bvec3 a)
{
    return (a.x == a.y) == a.z;
}

void main()
{
    bvec3 in0 = bvec3(a_in0);

    out0 = func(in0);
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
