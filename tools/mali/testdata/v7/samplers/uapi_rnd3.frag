/* dEQP-GLES2.functional.uniform_api.random.3, as dEQP's log printed it */
varying mediump float v_vtxOut;


void main (void)
{
    mediump float result = v_vtxOut;
    gl_FragColor = vec4(result, result, result, 1.0);
}
