#version 300 es
flat in lowp uint v_in0;
flat in lowp uint v_in1;
layout(location = 0) out lowp uint o_out;
void main()
{
    o_out = v_in0 * v_in1;
}
