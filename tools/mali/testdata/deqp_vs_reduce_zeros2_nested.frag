varying mediump float v_vtxOut;

void main (void)
{
    gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0);
}
