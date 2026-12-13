#version 300 es
flat in mediump int v_in0;
flat in mediump int v_in1;
layout(location = 0) out mediump int o_out;
void main()
{
    o_out = v_in0 * v_in1;
}
