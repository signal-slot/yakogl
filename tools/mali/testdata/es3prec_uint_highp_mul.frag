#version 300 es
flat in highp uint v_in0;
flat in highp uint v_in1;
layout(location = 0) out highp uint o_out;
void main()
{
    o_out = v_in0 * v_in1;
}
