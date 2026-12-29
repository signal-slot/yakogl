precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float v_out0;
bool out0;


bool func (bool a)
{
    return !a;
}

void main()
{
    bool in0 = bool(a_in0);

    out0 = func(in0);
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
