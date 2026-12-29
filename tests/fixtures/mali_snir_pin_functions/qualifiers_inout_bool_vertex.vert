precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float v_out0;
bool out0;


void func (inout bool a)
{
    a = !a;
}

void main()
{
    bool in0 = bool(a_in0);

    bool f = true;
    func(f);
    out0 = (in0 == f);
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
